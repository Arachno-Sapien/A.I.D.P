use crate::connections::{AppError, Services};
use crate::gateway::ToolSpec;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

pub mod client;
pub mod hub;
pub mod oauth;
pub mod online;

pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// What a server may answer with. Some online ones (TinyFish) answer only with the newest;
/// for tools, which is all A.I.D.P uses, they are the same.
pub const ACCEPTED_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub const START_TIMEOUT: Duration = Duration::from_secs(120);
pub const LIST_TIMEOUT: Duration = Duration::from_secs(30);
pub const CALL_TIMEOUT: Duration = Duration::from_secs(120);
pub const IDLE_STOP: Duration = Duration::from_secs(600);
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_TOOLS_PER_SERVER: usize = 64;
pub const MAX_DESCRIPTION_CHARS: usize = 1024;
pub const MAX_COMMAND_CHARS: usize = 2000;
pub const STDERR_TAIL_BYTES: usize = 4096;
pub const NAME_PREFIX: &str = "mcp__";

#[derive(Debug, Clone, PartialEq)]
pub enum McpError {
    Start { message: String },
    Closed { stderr: String },
    Timeout,
    Stopped,
    Protocol { message: String },
    Rpc { code: i32, message: String },
    /// An online server wants the user to sign in, or to sign in again.
    SignIn,
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start { message } => write!(f, "The server could not be started: {message}"),
            Self::Closed { stderr } if stderr.is_empty() => write!(f, "The server stopped."),
            Self::Closed { stderr } => {
                write!(f, "The server stopped. Its last output: {stderr}")
            }
            Self::Timeout => write!(f, "The server did not answer in time."),
            Self::Stopped => write!(f, "Stopped."),
            Self::Protocol { message } => {
                write!(f, "The server sent something unexpected: {message}")
            }
            Self::Rpc { message, .. } => write!(f, "The server refused: {message}"),
            Self::SignIn => write!(
                f,
                "It needs you to sign in: Settings → Outside tools, then Sign in or Use a token."
            ),
        }
    }
}

impl std::error::Error for McpError {}

#[derive(Serialize, Deserialize, specta::Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub id: u32,
    pub name: String,
    pub command: String,
    pub enabled: bool,
    /// Calls to this server run without a Run/Deny card (decision 0029). Off by default.
    pub auto_approve: bool,
    /// For an online server (decision 0039), whose command is a web address: whether the
    /// user signed in to it or gave it a token. `None` for a program.
    pub signed_in: Option<bool>,
}

/// A server's command in a few words, for the model: an online one's host, or the
/// start of a program's command line.
pub fn describe(command: &str) -> String {
    match web_address(command) {
        Some(url) => format!("online, {}", url.host_str().unwrap_or("")),
        None => {
            let short: String = command.chars().take(60).collect();
            if short.len() < command.len() { format!("{short}…") } else { short }
        }
    }
}

/// Whether the command is a web address: an online server instead of a program.
fn looks_online(command: &str) -> bool {
    let starts = |p: &str| command.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    starts("https://") || starts("http://")
}

/// The address of an online server, or `None` for a program.
pub fn web_address(command: &str) -> Option<reqwest::Url> {
    looks_online(command).then(|| reqwest::Url::parse(command).ok()).flatten()
}

/// Plain http is for this computer only: a sign-in rides on every request.
pub fn is_safe_address(url: &reqwest::Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => is_this_computer(url),
        _ => false,
    }
}

pub fn is_this_computer(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        let host = host.trim_start_matches('[').trim_end_matches(']');
        host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
    })
}

/// `mcp__{server}__{tool}`, or `None` when the tool name is empty, has a character outside
/// `[A-Za-z0-9_-]`, or the full name is over 64 characters.
pub fn full_name(server: &str, tool: &str) -> Option<String> {
    if server.is_empty()
        || server.contains('_')
        || tool.is_empty()
        || !tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let name = format!("{NAME_PREFIX}{server}__{tool}");
    (name.len() <= 64).then_some(name)
}

/// `("browser", "browser_click")` for `"mcp__browser__browser_click"`; `None` for anything else.
/// Splits at the first `"__"` after the prefix (server names hold no underscore).
pub fn split_name(full: &str) -> Option<(&str, &str)> {
    let rest = full.strip_prefix(NAME_PREFIX)?;
    let (server, tool) = rest.split_once("__")?;
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    Some((server, tool))
}

/// Ok when 1–16 characters of `[a-z0-9]` and not a device name Windows reserves,
/// since the server runs in a folder named after it.
pub fn check_server_name(name: &str) -> Result<(), String> {
    let device = matches!(name, "con" | "prn" | "aux" | "nul")
        || (name.len() == 4
            && (name.starts_with("com") || name.starts_with("lpt"))
            && matches!(name.as_bytes()[3], b'1'..=b'9'));
    if device {
        return Err("That name is reserved by Windows; choose another.".to_string());
    }
    if !name.is_empty()
        && name.len() <= 16
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9'))
    {
        Ok(())
    } else {
        Err("Use 1 to 16 lowercase letters and digits for the name.".to_string())
    }
}

/// Trims; Err when empty, over `MAX_COMMAND_CHARS`, or holding a control character.
pub fn check_command(command: &str) -> Result<String, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("Enter the command that starts the server.".to_string());
    }
    if trimmed.chars().count() > MAX_COMMAND_CHARS {
        return Err("The command is too long.".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("The command must be one line of plain text.".to_string());
    }
    if looks_online(trimmed) {
        let url = web_address(trimmed).filter(|_| !trimmed.contains(char::is_whitespace));
        let Some(url) = url else {
            return Err("That web address isn't valid.".to_string());
        };
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Leave the user name and password out of the address.".to_string());
        }
        if !is_safe_address(&url) {
            return Err("Use an https:// address.".to_string());
        }
    }
    Ok(trimmed.to_string())
}

/// An object schema stays, minus a top-level `"$schema"` key, plus `"type":"object"` if it has
/// no `"type"`; anything else becomes `{"type":"object","properties":{}}`.
pub fn normalise_schema(schema: &Value) -> Value {
    let Some(obj) = schema.as_object() else {
        return json!({ "type": "object", "properties": {} });
    };
    if let Some(t) = obj.get("type")
        && t.as_str() != Some("object")
    {
        return json!({ "type": "object", "properties": {} });
    }
    let mut copy = obj.clone();
    copy.remove("$schema");
    copy.entry("type".to_string())
        .or_insert_with(|| Value::String("object".to_string()));
    Value::Object(copy)
}

/// Converts a server's `RemoteTool` list into normalized `ToolSpec`s capped at `MAX_TOOLS_PER_SERVER`.
pub fn to_specs(server: &str, tools: &[client::RemoteTool]) -> Vec<ToolSpec> {
    let mut seen = HashSet::new();
    let mut specs = Vec::new();
    for tool in tools {
        if specs.len() >= MAX_TOOLS_PER_SERVER {
            break;
        }
        let Some(name) = full_name(server, &tool.name) else {
            continue;
        };
        if !seen.insert(name.clone()) {
            continue;
        }
        let description: String = tool
            .description
            .chars()
            .take(MAX_DESCRIPTION_CHARS)
            .collect();
        specs.push(ToolSpec {
            name,
            description,
            schema: normalise_schema(&tool.schema),
        });
    }
    specs
}

impl Services {
    pub fn mcp_servers(&self) -> Result<Vec<ServerConfig>, AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let mut servers = crate::db::mcp::list(&conn)?;
        drop(conn);
        for server in servers.iter_mut().filter(|s| web_address(&s.command).is_some()) {
            server.signed_in = Some(oauth::load(self.secrets().as_ref(), server.id).is_some());
        }
        Ok(servers)
    }

    /// The command trimmed, if a server with this name and command can be added.
    pub fn check_new_mcp_server(&self, name: &str, command: &str) -> Result<String, AppError> {
        check_server_name(name).map_err(|message| AppError::InvalidInput { message })?;
        let command =
            check_command(command).map_err(|message| AppError::InvalidInput { message })?;
        if self.mcp_servers()?.iter().any(|s| s.name == name) {
            return Err(AppError::InvalidInput {
                message: "A server with that name already exists.".to_string(),
            });
        }
        Ok(command)
    }

    pub fn add_mcp_server(&self, name: &str, command: &str) -> Result<ServerConfig, AppError> {
        let command = self.check_new_mcp_server(name, command)?;
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let id = crate::db::mcp::add(&conn, name, &command)?;
        Ok(ServerConfig {
            id,
            name: name.to_string(),
            enabled: true,
            auto_approve: false,
            signed_in: web_address(&command).map(|_| false),
            command,
        })
    }

    pub fn set_mcp_server_enabled(&self, id: u32, enabled: bool) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let changed = crate::db::mcp::set_enabled(&conn, id, enabled)?;
        if changed == 0 {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    pub fn set_mcp_server_auto_approve(&self, id: u32, on: bool) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        if crate::db::mcp::set_auto_approve(&conn, id, on)? == 0 {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    pub fn delete_mcp_server(&self, id: u32) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let changed = crate::db::mcp::delete(&conn, id)?;
        if changed == 0 {
            return Err(AppError::NotFound);
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::mcp::client::RemoteTool;
    use serde_json::json;

    #[test]
    fn tool_name_table() {
        assert_eq!(
            full_name("browser", "browser_click").as_deref(),
            Some("mcp__browser__browser_click")
        );
        assert_eq!(full_name("a", "get-item_2").as_deref(), Some("mcp__a__get-item_2"));
        assert_eq!(full_name("a", "has.dot"), None);
        assert_eq!(full_name("a", "has space"), None);
        assert_eq!(full_name("a", ""), None);
        // "mcp__" (5) + "a" (1) + "__" (2) + 56 = 64, the most a provider takes.
        assert_eq!(full_name("a", &"x".repeat(56)).map(|n| n.len()), Some(64));
        assert_eq!(full_name("a", &"x".repeat(57)), None);
        assert_eq!(
            split_name("mcp__browser__browser_click"),
            Some(("browser", "browser_click"))
        );
        assert_eq!(split_name("mcp__a__b__c"), Some(("a", "b__c")));
        assert_eq!(split_name("read_file"), None);
        assert_eq!(split_name("mcp__nounderscore"), None);
    }

    #[test]
    fn server_name_table() {
        assert_eq!(check_server_name("browser"), Ok(()));
        assert_eq!(check_server_name("a1"), Ok(()));
        let msg = "Use 1 to 16 lowercase letters and digits for the name.".to_string();
        assert_eq!(check_server_name(""), Err(msg.clone()));
        assert_eq!(check_server_name("Browser"), Err(msg.clone()));
        assert_eq!(check_server_name("my_server"), Err(msg.clone()));
        assert_eq!(check_server_name("a-b"), Err(msg.clone()));
        assert_eq!(check_server_name(&"a".repeat(17)), Err(msg));
        // The server's folder is named after it, and Windows refuses these folder names.
        for reserved in ["con", "prn", "aux", "nul", "com1", "lpt9"] {
            assert_eq!(
                check_server_name(reserved),
                Err("That name is reserved by Windows; choose another.".to_string())
            );
        }
        assert_eq!(check_server_name("console"), Ok(()));
        assert_eq!(check_server_name("com0"), Ok(()));
    }

    #[test]
    fn command_table() {
        assert_eq!(check_command("  npx x  "), Ok("npx x".to_string()));
        assert_eq!(
            check_command(""),
            Err("Enter the command that starts the server.".to_string())
        );
        assert_eq!(
            check_command("   "),
            Err("Enter the command that starts the server.".to_string())
        );
        assert_eq!(
            check_command("a\nb"),
            Err("The command must be one line of plain text.".to_string())
        );
        assert_eq!(
            check_command("a\u{7}b"),
            Err("The command must be one line of plain text.".to_string())
        );
        assert_eq!(
            check_command(&"a".repeat(2001)),
            Err("The command is too long.".to_string())
        );
    }

    #[test]
    fn schema_is_normalised() {
        assert_eq!(
            normalise_schema(&json!({
                "type": "object",
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "properties": { "a": {} }
            })),
            json!({
                "type": "object",
                "properties": { "a": {} }
            })
        );
        assert_eq!(
            normalise_schema(&json!({ "properties": {} })),
            json!({ "type": "object", "properties": {} })
        );
        for bad in [json!(null), json!("str"), json!([])] {
            assert_eq!(
                normalise_schema(&bad),
                json!({ "type": "object", "properties": {} })
            );
        }
    }

    #[test]
    fn to_specs_skips_and_cuts() {
        let tools = vec![
            RemoteTool {
                name: "ok".to_string(),
                description: "first".to_string(),
                schema: json!({"type": "object"}),
            },
            RemoteTool {
                name: "bad.name".to_string(),
                description: "skipped".to_string(),
                schema: json!({"type": "object"}),
            },
            RemoteTool {
                name: "ok".to_string(),
                description: "duplicate".to_string(),
                schema: json!({"type": "object"}),
            },
            RemoteTool {
                name: "long".to_string(),
                description: "z".repeat(2000),
                schema: json!(null),
            },
        ];
        let specs = to_specs("s", &tools);
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].name, "mcp__s__ok");
        assert_eq!(specs[0].description, "first");
        assert_eq!(specs[1].name, "mcp__s__long");
        assert_eq!(specs[1].description.chars().count(), 1024);
        assert_eq!(specs[1].schema, json!({"type": "object", "properties": {}}));

        let many: Vec<RemoteTool> = (0..70)
            .map(|i| RemoteTool {
                name: format!("tool_{i}"),
                description: String::new(),
                schema: json!({"type": "object"}),
            })
            .collect();
        assert_eq!(to_specs("s", &many).len(), 64);
    }
}

