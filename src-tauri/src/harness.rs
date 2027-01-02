//! Coding agents (harnesses), each in a terminal tab: the ones `ollama launch` starts
//! on a local model (decision 0042), the user's own (decision 0044), and any of them
//! on a cloud model through the relay (decision 0045).

use crate::connections::{AppError, Services};
use crate::ollama::OLLAMA_URL;
use crate::ollama::process::first_in;
use crate::relay::{Host, Lease, Relay, Use};
use crate::tools::run::is_hidden;
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Harness {
    ClaudeCode,
    Codex,
    OpenCode,
    /// One the user saved in Settings, by its name.
    Custom(String),
}

impl Harness {
    pub const ALL: [Harness; 3] = [Harness::ClaudeCode, Harness::Codex, Harness::OpenCode];

    /// A built-in one's program, which is also the name `ollama launch` takes.
    pub fn program(&self) -> &str {
        match self {
            Harness::ClaudeCode => "claude",
            Harness::Codex => "codex",
            Harness::OpenCode => "opencode",
            Harness::Custom(name) => name,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Harness::ClaudeCode => "Claude Code",
            Harness::Codex => "Codex",
            Harness::OpenCode => "OpenCode",
            Harness::Custom(name) => name,
        }
    }
}

/// Windows installers leave a program or a `.cmd` shim.
#[cfg(target_os = "windows")]
const EXTENSIONS: &[&str] = &[".exe", ".cmd"];
#[cfg(not(target_os = "windows"))]
const EXTENSIONS: &[&str] = &[""];

/// The harnesses on this computer.
pub fn installed() -> Vec<Harness> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    installed_in(std::env::split_paths(&path), home.as_deref().map(Path::new))
}

/// `installed`, with the folders to look in: PATH's, then the ones under `home`
/// that `ollama launch` also tries.
pub fn installed_in(path: impl IntoIterator<Item = PathBuf>, home: Option<&Path>) -> Vec<Harness> {
    let path: Vec<PathBuf> = path.into_iter().collect();
    Harness::ALL
        .into_iter()
        .filter(|harness| find_in(harness, &path, home).is_some())
        .collect()
}

/// Where a built-in harness's program is.
pub fn find(harness: &Harness) -> Option<PathBuf> {
    let path: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    find_in(harness, &path, home.as_deref().map(Path::new))
}

/// Folder by folder, as the system would look.
fn find_in(harness: &Harness, path: &[PathBuf], home: Option<&Path>) -> Option<PathBuf> {
    let fallbacks: &[&str] = match harness {
        Harness::ClaudeCode => &[".local/bin", ".claude/local"],
        Harness::Codex => &[],
        Harness::OpenCode => &[".opencode/bin"],
        Harness::Custom(_) => return None,
    };
    let fallbacks = home.into_iter().flat_map(|h| fallbacks.iter().map(|f| h.join(f)));
    path.iter().cloned().chain(fallbacks).find_map(|dir| {
        EXTENSIONS
            .iter()
            .find_map(|ext| first_in([dir.clone()], &format!("{}{ext}", harness.program())))
    })
}

/// `ollama launch` for `harness` on `model`. It is started directly, so no shell
/// reads the model's name, and nothing here skips the harness's own prompts.
pub fn command(ollama: &Path, harness: Harness, model: &str) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(ollama);
    cmd.args(["launch", harness.program(), "--model", model]);
    // A.I.D.P's own Ollama, whatever the user's variable points at.
    cmd.env("OLLAMA_HOST", OLLAMA_URL.trim_start_matches("http://"));
    if cfg!(windows) {
        // cmd.exe looks for programs in the open folder first, and npm's `codex.cmd`
        // runs a bare `node`: a folder could plant one.
        cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    } else {
        cmd.env("TERM", "xterm-256color");
    }
    bypass_proxy(&mut cmd);
    cmd
}

/// The settings key the user's own coding agents are saved under, as a JSON list.
pub const CUSTOM_KEY: &str = "custom_harnesses";

/// A coding agent the user saved: a command with `{model}` where the model's name goes.
#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
pub struct CustomHarness {
    pub name: String,
    pub command: String,
}

/// The entry to save, or why it can't be.
pub fn check_custom(
    name: &str,
    command: &str,
    saved: &[CustomHarness],
) -> Result<CustomHarness, String> {
    let (name, command) = (name.trim(), command.trim());
    let hidden = |text: &str| text.chars().any(|c| c.is_control() || is_hidden(c));
    let lower = name.to_lowercase();
    let taken = Harness::ALL
        .iter()
        .map(Harness::label)
        .chain(saved.iter().map(|h| h.name.as_str()))
        .any(|other| other.to_lowercase() == lower);
    let problem = if name.is_empty() || name.chars().count() > 40 {
        "Give it a name of up to 40 characters."
    } else if command.is_empty() || command.chars().count() > 500 {
        "Give it a command of up to 500 characters."
    } else if hidden(name) || hidden(command) {
        "The name and the command can't hold line breaks or hidden characters."
    } else if taken {
        "That name is already taken."
    } else if !command.contains("{model}") {
        // Without it the program would pick its own model, while the tab names the local one.
        "Put {model} in the command, where the model's name goes."
    } else {
        return Ok(CustomHarness {
            name: name.to_string(),
            command: command.to_string(),
        });
    };
    Err(problem.to_string())
}

/// Runs `line` in the system's shell.
fn shell(line: &str) -> CommandBuilder {
    if cfg!(windows) {
        // In a variable: portable-pty would escape the command's quotes in a way
        // cmd.exe doesn't read.
        let mut cmd = CommandBuilder::new("cmd.exe");
        cmd.args(["/D", "/C", "call", "%AIDP_COMMAND%"]);
        cmd.env("AIDP_COMMAND", line);
        // No programs from the open folder (decision 0043).
        cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
        cmd
    } else {
        let mut cmd = CommandBuilder::new("sh");
        cmd.args(["-c", line]);
        cmd.env("TERM", "xterm-256color");
        cmd
    }
}

/// The user's own command on `model`, run by the system's shell. `model` must have
/// passed the model name check, so it can't add to the command.
pub fn custom_command(command: &str, model: &str) -> CommandBuilder {
    let mut cmd = shell(&command.replace("{model}", model));
    let openai = format!("{OLLAMA_URL}/v1");
    // The keys are placeholders, so a real one in the user's environment isn't used.
    for (name, value) in [
        ("OPENAI_BASE_URL", openai.as_str()),
        ("OPENAI_API_BASE", &openai),
        ("ANTHROPIC_BASE_URL", OLLAMA_URL),
        ("OLLAMA_HOST", OLLAMA_URL.trim_start_matches("http://")),
        ("OLLAMA_API_BASE", OLLAMA_URL),
        ("OPENAI_API_KEY", "ollama"),
        ("ANTHROPIC_AUTH_TOKEN", "ollama"),
        ("ANTHROPIC_API_KEY", ""),
    ] {
        cmd.env(name, value);
    }
    bypass_proxy(&mut cmd);
    cmd
}

/// What an agent is told when the model's context window isn't known.
const UNKNOWN_WINDOW: u32 = 128_000;

/// What a harness on a cloud model is started with. None of it is the provider's key.
pub struct Cloud<'a> {
    /// The relay's address, without a path.
    pub root: &'a str,
    /// The session's key.
    pub key: &'a str,
    pub model: &'a str,
    pub window: Option<u32>,
    /// Whose formats the provider takes.
    pub speaks: Host,
}

pub enum Agent<'a> {
    ClaudeCode(&'a Path),
    Codex(&'a Path),
    /// With its major version: 1 and 2 are set up differently.
    OpenCode(&'a Path, u32),
    /// The user's own command.
    Custom(&'a str),
}

/// A cloud model's id goes into a command line, so it may hold only what a shell
/// takes as it is, and can't pass for an option.
fn check_cloud_model(model: &str) -> Result<(), String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._:/-@~+".contains(c);
    if model.is_empty() || model.len() > 200 || model.starts_with('-') || !model.chars().all(plain) {
        return Err("This model's name has characters a coding agent can't be given.".to_string());
    }
    Ok(())
}

/// Why this harness can't run on this connection, if it can't.
pub fn check_cloud(harness: &Harness, speaks: Host, opencode: u32) -> Result<(), String> {
    match harness {
        Harness::Codex if speaks == Host::Anthropic => {
            Err("Codex can't use Anthropic's models. Use Claude Code.".to_string())
        }
        Harness::OpenCode if speaks == Host::Anthropic && opencode >= 2 => {
            Err("OpenCode 2 can't use this connection yet. Use Claude Code.".to_string())
        }
        _ => Ok(()),
    }
}

/// Runs the program at `path` with `args` in the shell. The path goes in a variable,
/// so nothing in it needs quoting.
fn program(path: &Path, args: &str) -> CommandBuilder {
    let variable = if cfg!(windows) { "%AIDP_PROGRAM%" } else { "$AIDP_PROGRAM" };
    let mut cmd = shell(&format!("\"{variable}\" {args}"));
    cmd.env("AIDP_PROGRAM", path);
    cmd
}

/// The command for `agent` on a cloud model, pointed at the relay (decision 0045).
/// The model's id has passed `check_cloud_model`.
pub fn cloud_command(agent: Agent, cloud: &Cloud) -> CommandBuilder {
    let Cloud { root, key, model, speaks, .. } = *cloud;
    let window = cloud.window.unwrap_or(UNKNOWN_WINDOW);
    let v1 = format!("{root}/v1");
    let mut cmd = match agent {
        Agent::ClaudeCode(path) => {
            let mut cmd = program(path, &format!("--model \"{model}\""));
            cmd.env("ANTHROPIC_BASE_URL", root);
            cmd.env("ANTHROPIC_AUTH_TOKEN", key);
            cmd.env("ANTHROPIC_API_KEY", "");
            cmd.env("CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST", "1");
            for other in ["BEDROCK", "VERTEX", "FOUNDRY", "ANTHROPIC_AWS", "ANTHROPIC_GOOGLE_CLOUD", "MANTLE", "GATEWAY"] {
                cmd.env(format!("CLAUDE_CODE_USE_{other}"), "");
            }
            for tier in ["OPUS", "SONNET", "HAIKU", "FABLE"] {
                cmd.env(format!("ANTHROPIC_DEFAULT_{tier}_MODEL"), model);
            }
            cmd.env("CLAUDE_CODE_SUBAGENT_MODEL", model);
            if speaks != Host::Anthropic {
                cmd.env("CLAUDE_CODE_ATTRIBUTION_HEADER", "0");
                cmd.env("CLAUDE_CODE_AUTO_MODE_SERVER", "0");
                // It takes a model it doesn't know for one with a million tokens.
                cmd.env("CLAUDE_CODE_MAX_CONTEXT_TOKENS", window.to_string());
            }
            if !speaks.takes_messages() {
                cmd.env("CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS", "1");
            }
            cmd
        }
        Agent::Codex(path) => {
            // No quotes in the values: Codex takes what isn't TOML as text.
            let args = format!(
                "-c model_provider=aidp -c model_providers.aidp.name=AIDP \
                 -c model_providers.aidp.base_url={v1} -c model_providers.aidp.env_key=AIDP_SESSION_KEY \
                 -c model_context_window={window} -m \"{model}\""
            );
            let mut cmd = program(path, &args);
            cmd.env("AIDP_SESSION_KEY", key);
            cmd
        }
        Agent::OpenCode(path, major) => {
            let limit = json!({ "context": window, "output": (window / 4).min(8192) });
            let models = json!({ model: { "name": model, "limit": limit } });
            let chosen = format!("aidp/{model}");
            let (args, config) = if major >= 2 {
                let config = json!({ "model": chosen, "providers": { "aidp": {
                    "package": "@opencode/ai/providers/openai-compatible",
                    "env": ["AIDP_SESSION_KEY"],
                    "settings": { "baseURL": v1 },
                    "models": models,
                } } });
                // Its shared service wouldn't see this launch's settings.
                ("--standalone".to_string(), config)
            } else {
                let package = if speaks == Host::Anthropic { "@ai-sdk/anthropic" } else { "@ai-sdk/openai-compatible" };
                let config = json!({ "model": chosen, "small_model": chosen, "provider": { "aidp": {
                    "npm": package,
                    "name": "A.I.D.P",
                    "options": { "baseURL": v1, "apiKey": key },
                    "models": models,
                } } });
                (format!("--model \"{chosen}\""), config)
            };
            let mut cmd = program(path, &args);
            cmd.env("OPENCODE_CONFIG_CONTENT", config.to_string());
            cmd.env("AIDP_SESSION_KEY", key);
            cmd
        }
        Agent::Custom(command) => {
            let mut cmd = shell(&command.replace("{model}", model));
            for (name, value) in [
                ("OPENAI_BASE_URL", v1.as_str()),
                ("OPENAI_API_BASE", &v1),
                ("ANTHROPIC_BASE_URL", root),
                ("ANTHROPIC_API_BASE", root),
                ("OPENAI_API_KEY", key),
                ("ANTHROPIC_AUTH_TOKEN", key),
                ("ANTHROPIC_API_KEY", key),
            ] {
                cmd.env(name, value);
            }
            cmd
        }
    };
    bypass_proxy(&mut cmd);
    cmd
}

/// A proxy set in the user's environment must not be asked for the relay or Ollama.
fn bypass_proxy(cmd: &mut CommandBuilder) {
    let mut hosts: Vec<String> = Vec::new();
    for name in ["NO_PROXY", "no_proxy"] {
        let inherited = cmd.get_env(name).and_then(|v| v.to_str()).filter(|v| !v.is_empty());
        if let Some(inherited) = inherited.filter(|v| !hosts.iter().any(|h| h == v)) {
            hosts.push(inherited.to_string());
        }
    }
    hosts.push("127.0.0.1,localhost".to_string());
    let hosts = hosts.join(",");
    cmd.env("NO_PROXY", &hosts);
    cmd.env("no_proxy", &hosts);
}

/// The major version in what `opencode --version` prints; 1 when it says none.
fn major_version(printed: &str) -> u32 {
    printed
        .split_whitespace()
        .last()
        .and_then(|v| v.trim_start_matches('v').split('.').next())
        .and_then(|major| major.parse().ok())
        .unwrap_or(1)
}

async fn opencode_version(path: &Path) -> u32 {
    let mut cmd = tokio::process::Command::new(path);
    cmd.arg("--version")
        .env("NoDefaultCurrentDirectoryInExePath", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    match tokio::time::timeout(std::time::Duration::from_secs(5), cmd.output()).await {
        Ok(Ok(output)) => major_version(&String::from_utf8_lossy(&output.stdout)),
        _ => 1,
    }
}

/// A harness's command on a connection's model, and the relay session it uses. What
/// can't work is refused before the session is opened. `own` is the command of a
/// harness the user saved.
#[allow(clippy::too_many_arguments)]
pub async fn cloud(
    services: &Services,
    relay: &Relay,
    id: u32,
    harness: &Harness,
    own: Option<&str>,
    connection_id: u32,
    model: &str,
    on_use: impl Fn(Use) + Send + Sync + 'static,
) -> Result<(CommandBuilder, Lease), AppError> {
    let invalid = |message: String| AppError::InvalidInput { message };
    check_cloud_model(model).map_err(invalid)?;
    let (upstream, window) = services.upstream_for(connection_id, model)?;
    let speaks = upstream.speaks();
    let path = match own {
        Some(_) => PathBuf::new(),
        None => find(harness).ok_or_else(|| invalid(format!("{} isn't installed.", harness.label())))?,
    };
    let version = match harness {
        Harness::OpenCode => opencode_version(&path).await,
        _ => 1,
    };
    check_cloud(harness, speaks, version).map_err(invalid)?;
    let agent = match (own, harness) {
        (Some(command), _) => Agent::Custom(command),
        (None, Harness::ClaudeCode) => Agent::ClaudeCode(&path),
        (None, Harness::Codex) => Agent::Codex(&path),
        (None, Harness::OpenCode) => Agent::OpenCode(&path, version),
        (None, Harness::Custom(name)) => {
            return Err(invalid(format!("{name} isn't in Settings anymore.")));
        }
    };
    let lease = relay
        .open(id, upstream, model.to_string(), on_use)
        .await
        .map_err(|message| AppError::Storage { message })?;
    let cloud = Cloud { root: lease.root(), key: lease.key(), model, window, speaks };
    Ok((cloud_command(agent, &cloud), lease))
}

/// The name of `model`'s copy with a big context. It is one tag, so Ollama's tag
/// rules apply: no `/` or `:`, 80 characters at most, no leading `-` or `.`.
pub fn copy_name(model: &str) -> String {
    let tag = model
        .strip_suffix(":latest")
        .unwrap_or(model)
        .replace(['/', ':'], "-");
    // The end of a long name is the part that tells models apart.
    let skip = tag.chars().count().saturating_sub(80);
    let tag: String = tag.chars().skip(skip).collect();
    format!("aidp-harness:{}", tag.trim_start_matches(['-', '.']))
}

/// A harness's first request is about 14,000 tokens, and the conversation grows from there.
const MIN_CONTEXT: u32 = 32_768;
/// What a copy gets unless the user set enough: room to finish a task.
const CONTEXT: u32 = 65_536;

/// The context a copy is made with, from the model's saved setting and its
/// maximum. None when the model can't hold enough for a harness.
pub fn context(set: Option<u32>, max: Option<u32>) -> Option<u32> {
    let wanted = set.filter(|n| *n >= MIN_CONTEXT).unwrap_or(CONTEXT);
    Some(max.map_or(wanted, |m| wanted.min(m))).filter(|n| *n >= MIN_CONTEXT)
}

/// Ollama cloud models already run at their full context.
pub fn is_cloud(model: &str) -> bool {
    model.ends_with(":cloud") || model.ends_with("-cloud")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn copy_name_table() {
        for (model, copy) in [
            ("qwen3.5:2b", "aidp-harness:qwen3.5-2b"),
            ("glm-4.7-flash:latest", "aidp-harness:glm-4.7-flash"),
            ("glm-4.7-flash", "aidp-harness:glm-4.7-flash"),
            ("hf.co/user/Model:Q4", "aidp-harness:hf.co-user-Model-Q4"),
        ] {
            assert_eq!(copy_name(model), copy, "{model}");
        }
    }

    #[test]
    fn a_long_name_fits_ollamas_tag_limit() {
        let long = format!("{}end:7b", "a".repeat(194));
        let tag = copy_name(&long)
            .strip_prefix("aidp-harness:")
            .unwrap()
            .to_string();
        assert_eq!(tag.len(), 80);
        assert!(tag.ends_with("end-7b"), "{tag}");
        // The cut can land on a separator or a dot, which can't start a tag.
        let cut = format!("x/.{}", "b".repeat(78));
        assert_eq!(copy_name(&cut), format!("aidp-harness:{}", "b".repeat(78)));
    }

    #[test]
    fn context_table() {
        for (set, max, expected) in [
            (None, None, Some(65_536)),
            (None, Some(262_144), Some(65_536)),
            (Some(8_192), Some(262_144), Some(65_536)),
            (Some(32_768), Some(262_144), Some(32_768)),
            (Some(131_072), Some(262_144), Some(131_072)),
            (Some(131_072), Some(40_000), Some(40_000)),
            (None, Some(32_768), Some(32_768)),
            (None, Some(32_767), None),
            (None, Some(8_192), None),
        ] {
            assert_eq!(context(set, max), expected, "{set:?} {max:?}");
        }
    }

    #[test]
    fn check_custom_table() {
        let saved = [CustomHarness {
            name: "Aider".to_string(),
            command: "aider {model}".to_string(),
        }];
        let check = |name: &str, command: &str| check_custom(name, command, &saved);
        assert_eq!(
            check("  Goose  ", "  goose --model {model}  "),
            Ok(CustomHarness {
                name: "Goose".to_string(),
                command: "goose --model {model}".to_string(),
            })
        );
        let forty = "n".repeat(40);
        let longest = format!("{{model}}{}", "c".repeat(493));
        assert!(check(&forty, &longest).is_ok());

        let name_length = "Give it a name of up to 40 characters.";
        let command_length = "Give it a command of up to 500 characters.";
        let taken = "That name is already taken.";
        let hidden = "The name and the command can't hold line breaks or hidden characters.";
        let no_model = "Put {model} in the command, where the model's name goes.";
        for (name, command, why) in [
            ("  ", "x {model}", name_length),
            (&"n".repeat(41), "x {model}", name_length),
            ("aIdEr", "x {model}", taken),
            ("claude code", "x {model}", taken),
            ("CODEX", "x {model}", taken),
            ("OpenCode", "x {model}", taken),
            ("a\u{202e}b", "x {model}", hidden),
            ("a\tb", "x {model}", hidden),
            ("ok", "   ", command_length),
            ("ok", &format!("{longest}c"), command_length),
            ("ok", "x {model}\ny", hidden),
            ("ok", "x\u{200b} {model}", hidden),
            ("ok", "aider --model qwen", no_model),
        ] {
            assert_eq!(check(name, command), Err(why.to_string()), "{name:?} {command:?}");
        }
    }

    #[test]
    fn cloud_model_ids() {
        for good in ["gpt-4o", "anthropic/claude-sonnet-4.5", "~vendor/x:free", "a@b+c_d"] {
            assert!(check_cloud_model(good).is_ok(), "{good}");
        }
        let long = "a".repeat(201);
        for bad in ["", "-m", "a b", "a&calc", "a\"b", "a%PATH%", "a$HOME", "a;b", "a|b", "a\nb", "é", &long] {
            assert!(check_cloud_model(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn major_versions() {
        for (printed, major) in [("1.14.3\n", 1), ("opencode v2.0.1", 2), ("", 1), ("dev", 1), ("10.0.0", 10)] {
            assert_eq!(major_version(printed), major, "{printed:?}");
        }
    }

    #[test]
    fn is_cloud_table() {
        assert!(is_cloud("glm-4.6:cloud"));
        assert!(is_cloud("gpt-oss:120b-cloud"));
        assert!(!is_cloud("qwen3.5:2b"));
        assert!(!is_cloud("cloud:7b"));
    }
}
