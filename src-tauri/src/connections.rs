use crate::db::connections::{
    delete_connection, get_connection, insert_connection, list_chat_models, list_connections,
    record_test, set_default_model, set_models, update_key_hint, ConnectionRow,
};
use crate::gateway::http::Clients;
use crate::gateway::url::{check_base_url, Transport};
use crate::gateway::{
    provider, ChatEvent, ChatMessage, ChatRequest, ConnectionKind, Effort, EffortSupport, ImageInput, LocalOptions,
    ModelInfo, ModelProvider, ProviderError, Usage,
};
use crate::harness::{CUSTOM_KEY, CustomHarness, check_custom, context, copy_name, is_cloud};
use crate::local_apps::LocalApp;
use crate::ollama::{local_num_ctx, valid_model_name, LocalModelView, Ollama};
use crate::relay::{Host, Upstream};
use crate::secrets::{key_hint, SecretError, SecretStore};
use rusqlite::{Connection, OptionalExtension};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::ipc::Channel;
use tokio_util::sync::CancellationToken;

/// A connection with no key (decision 0034): an OpenAI-compatible server on this
/// computer or the local network, added without one, so its key hint is empty.
/// Cloud addresses and Anthropic connections always need a key.
fn keyless(kind: ConnectionKind, base_url: &str, key_hint: &str) -> bool {
    kind == ConnectionKind::OpenaiCompat
        && key_hint.is_empty()
        && check_base_url(base_url) == Some(Transport::LocalHttp)
}

/// A local model server auto-detect checks: its preset id (as in the Add a model
/// dialog), its name and the base URL it serves at by default.
pub struct LocalCandidate<'a> {
    pub preset: &'a str,
    pub label: &'a str,
    pub base_url: &'a str,
}

/// Where LM Studio, LM Studio Bionic and Jan serve by default. Bionic's port is
/// the one its own settings use on the dev machine (2026-12-04).
pub const LOCAL_SERVERS: [LocalCandidate<'static>; 3] = [
    LocalCandidate { preset: "lmstudio", label: "LM Studio", base_url: "http://127.0.0.1:1234/v1" },
    LocalCandidate {
        preset: "bionic",
        label: "LM Studio Bionic",
        base_url: "http://127.0.0.1:1235/v1",
    },
    LocalCandidate { preset: "jan", label: "Jan", base_url: "http://127.0.0.1:1337/v1" },
];

/// A local server that answered: how many models it lists now, or that it wants a key.
#[derive(Serialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalServer {
    pub preset: String,
    pub label: String,
    pub base_url: String,
    pub models: u32,
    pub needs_key: bool,
}

/// A server on this computer takes a connection within milliseconds. Windows needs two
/// seconds to say that nobody listens on a port, which is too long to wait for.
const LOCAL_CONNECT: std::time::Duration = std::time::Duration::from_millis(300);

/// One quick, keyless look at a local server's model list. None when it is not
/// running, or what answers is not an OpenAI-compatible server.
async fn probe_local_server(http: &Clients, c: &LocalCandidate<'_>) -> Option<LocalServer> {
    let connect = tokio::net::TcpStream::connect(server_address(c.base_url)?);
    tokio::time::timeout(LOCAL_CONNECT, connect).await.ok()?.ok()?;
    let resp = http
        .for_url(c.base_url)
        .get(format!("{}/models", c.base_url))
        .timeout(std::time::Duration::from_millis(1500))
        .send()
        .await
        .ok()?;
    let found = |models, needs_key| LocalServer {
        preset: c.preset.to_string(),
        label: c.label.to_string(),
        base_url: c.base_url.to_string(),
        models,
        needs_key,
    };
    match resp.status().as_u16() {
        401 | 403 => Some(found(0, true)),
        200 => {
            let body: serde_json::Value = resp.json().await.ok()?;
            let count = body.get("data")?.as_array()?.len();
            Some(found(u32::try_from(count).unwrap_or(u32::MAX), false))
        }
        _ => None,
    }
}

/// The host and port a base URL points at, with localhost spelled 127.0.0.1, so a
/// server added either way is recognised.
fn server_address(base_url: &str) -> Option<String> {
    let url = reqwest::Url::parse(base_url).ok()?;
    let host = match url.host_str()? {
        "localhost" => "127.0.0.1",
        h => h,
    };
    Some(format!("{host}:{}", url.port_or_known_default()?))
}

#[derive(Deserialize, Type, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewConnection {
    pub kind: ConnectionKind,
    pub label: String,
    pub base_url: String,
    pub api_key: String,
}

impl std::fmt::Debug for NewConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewConnection")
            .field("kind", &self.kind)
            .field("label", &self.label)
            .field("base_url", &self.base_url)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionView {
    pub id: u32,
    pub kind: ConnectionKind,
    pub label: String,
    pub base_url: String,
    pub key_hint: String,
    pub last_tested_at: Option<u32>,
    pub last_test_ok: Option<bool>,
}

impl From<ConnectionRow> for ConnectionView {
    fn from(r: ConnectionRow) -> Self {
        Self {
            id: r.id,
            kind: r.kind,
            label: r.label,
            base_url: r.base_url,
            key_hint: r.key_hint,
            last_tested_at: r.last_tested_at,
            last_test_ok: r.last_test_ok,
        }
    }
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AddedConnection {
    pub connection: ConnectionView,
    pub available: Vec<ModelInfo>,
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatModel {
    pub connection_id: u32,
    pub connection_label: String,
    pub model_id: String,
    pub display_name: String,
    pub is_default: bool,
    pub supports_tools: Option<bool>,
    /// From Ollama's capabilities for local models, set by the user for cloud ones; absent means unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_vision: Option<bool>,
    pub is_local: bool,
    pub context_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_support: Option<EffortSupport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
    // Decision 0020: each one's colours live in src/features/settings/themes.ts.
    Glass,
    Soft,
    Cyber,
    Elegant,
}

impl Theme {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
            Self::Glass => "glass",
            Self::Soft => "soft",
            Self::Cyber => "cyber",
            Self::Elegant => "elegant",
        }
    }

    /// The stored setting; anything unknown (a typo, a newer version's theme) is Dark.
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("light") => Self::Light,
            Some("system") => Self::System,
            Some("glass") => Self::Glass,
            Some("soft") => Self::Soft,
            Some("cyber") => Self::Cyber,
            Some("elegant") => Self::Elegant,
            _ => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum KeepAlive {
    #[default]
    OllamaDefault,
    FiveMinutes,
    ThirtyMinutes,
    OneHour,
    UntilFreed,
    AfterEachReply,
}

impl KeepAlive {
    pub fn seconds(&self) -> Option<i32> {
        match self {
            Self::OllamaDefault => None,
            Self::FiveMinutes => Some(300),
            Self::ThirtyMinutes => Some(1800),
            Self::OneHour => Some(3600),
            Self::UntilFreed => Some(-1),
            Self::AfterEachReply => Some(0),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OllamaDefault => "ollamaDefault",
            Self::FiveMinutes => "fiveMinutes",
            Self::ThirtyMinutes => "thirtyMinutes",
            Self::OneHour => "oneHour",
            Self::UntilFreed => "untilFreed",
            Self::AfterEachReply => "afterEachReply",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("fiveMinutes") => Self::FiveMinutes,
            Some("thirtyMinutes") => Self::ThirtyMinutes,
            Some("oneHour") => Self::OneHour,
            Some("untilFreed") => Self::UntilFreed,
            Some("afterEachReply") => Self::AfterEachReply,
            _ => Self::OllamaDefault,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

impl TextSize {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::ExtraLarge => "extraLarge",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("small") => Self::Small,
            Some("large") => Self::Large,
            Some("extraLarge") => Self::ExtraLarge,
            _ => Self::Medium,
        }
    }
}

/// The zoom levels the app accepts, in percent.
const ZOOM_RANGE: std::ops::RangeInclusive<u16> = 50..=200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: Theme,
    pub keep_alive: KeepAlive,
    pub check_updates_at_start: bool,
    /// Added to every chat and task (decision 0046); empty means none.
    pub custom_instructions: String,
    pub text_size: TextSize,
    /// Percent.
    pub zoom: u16,
}

pub(crate) const CUSTOM_INSTRUCTIONS_KEY: &str = "custom_instructions";

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AppError {
    Provider { error: ProviderError },
    NotFound,
    KeyMissing,
    InvalidInput { message: String },
    InsecureUrl { url: String },
    Keychain { message: String },
    Storage { message: String },
    Ollama { message: String },
    Update { message: String },
    /// LM Studio or Jan couldn't be started (decision 0035).
    LocalApp { message: String },
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Storage {
            message: e.to_string(),
        }
    }
}

impl From<ProviderError> for AppError {
    fn from(error: ProviderError) -> Self {
        AppError::Provider { error }
    }
}

pub(crate) fn now_secs() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}

/// Every request with a model name from the UI checks it first.
pub(crate) fn check_model_name(name: &str) -> Result<(), AppError> {
    if valid_model_name(name) {
        Ok(())
    } else {
        Err(AppError::InvalidInput {
            message: "Invalid model name.".to_string(),
        })
    }
}

pub struct Services {
    pub(crate) db: Mutex<Connection>,
    secrets: Arc<dyn SecretStore>,
    http: Clients,
    ollama_url: String,
}

impl Services {
    pub(crate) fn secrets(&self) -> &Arc<dyn SecretStore> {
        &self.secrets
    }

    /// Any folder is for commands that are harmless wherever they run: one that looks
    /// risky can be allowed in a single folder only (decision 0038).
    pub fn check_allow(folder: &str, command: &str) -> Result<(), AppError> {
        if folder == crate::db::commands::ANY_FOLDER && crate::tools::risky::command(command) {
            return Err(AppError::InvalidInput {
                message: "This command may delete, send or change something hard to undo, so it can only be allowed in one folder.".to_string(),
            });
        }
        Ok(())
    }

    /// Commands the user chose to always allow (decision 0030).
    pub fn allow_command(&self, folder: &str, command: &str) -> Result<(), AppError> {
        Self::check_allow(folder, command)?;
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        crate::db::commands::allow(&conn, folder, command).map_err(AppError::from)
    }

    pub fn is_command_allowed(&self, folder: &str, command: &str) -> Result<bool, AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        crate::db::commands::is_allowed(&conn, folder, command).map_err(AppError::from)
    }

    pub fn allowed_commands(&self) -> Result<Vec<crate::db::commands::AllowedCommand>, AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        crate::db::commands::list(&conn).map_err(AppError::from)
    }

    pub fn remove_allowed_command(&self, folder: &str, command: &str) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        if crate::db::commands::remove(&conn, folder, command)? == 0 {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    pub fn new(db: Connection, secrets: Arc<dyn SecretStore>, http: reqwest::Client) -> Self {
        Self {
            db: Mutex::new(db),
            secrets,
            http: Clients::new(http),
            ollama_url: crate::ollama::OLLAMA_URL.to_string(),
        }
    }

    pub fn with_ollama_url(mut self, url: String) -> Self {
        self.ollama_url = url;
        self
    }

    pub fn ollama(&self) -> Ollama {
        Ollama::new(self.http.for_url(&self.ollama_url), self.ollama_url.clone())
    }

    pub fn db_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, AppError> {
        self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })
    }

    pub async fn add_connection(&self, input: NewConnection) -> Result<AddedConnection, AppError> {
        let label = input.label.trim();
        let key = input.api_key.trim();
        if label.is_empty() {
            return Err(AppError::InvalidInput {
                message: "label cannot be blank".to_string(),
            });
        }

        let mut base_url = input.base_url.trim().to_string();
        if base_url.ends_with('/') {
            base_url.pop();
        }
        if check_base_url(&base_url).is_none() {
            return Err(AppError::InsecureUrl { url: base_url });
        }
        // Only a local OpenAI-compatible server may go without a key (decision 0034).
        if key.is_empty() && !keyless(input.kind, &base_url, "") {
            return Err(AppError::InvalidInput {
                message: "key cannot be empty".to_string(),
            });
        }

        let secret_key = SecretString::from(key.to_string());
        let prov = provider(
            input.kind,
            self.http.for_url(&base_url),
            base_url.clone(),
            secret_key.clone(),
        );
        let available = prov.list_models().await?;

        let hint = if key.is_empty() {
            String::new()
        } else {
            key_hint(&secret_key)
        };
        let now = now_secs();
        let id = {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            insert_connection(&db, input.kind, label, &base_url, &hint, now)?
        };

        // A keyless local server has nothing to keep in the keychain.
        let stored = if key.is_empty() {
            Ok(())
        } else {
            self.secrets.set(id, &secret_key)
        };
        if let Err(e) = stored {
            if let Ok(db) = self.db.lock() {
                let _ = delete_connection(&db, id);
            }
            return Err(match e {
                SecretError::Unavailable(m) => AppError::Keychain { message: m },
                SecretError::NotFound => AppError::Keychain {
                    message: "failed to store key".to_string(),
                },
            });
        }

        let connection = ConnectionView {
            id,
            kind: input.kind,
            label: label.to_string(),
            base_url,
            key_hint: hint,
            last_tested_at: Some(now),
            last_test_ok: Some(true),
        };

        Ok(AddedConnection {
            connection,
            available,
        })
    }

    /// The local servers among `candidates` that are running now and not yet added
    /// as a connection. All are checked at once, with no key.
    pub async fn detect_local_servers(&self, candidates: &[LocalCandidate<'_>]) -> Vec<LocalServer> {
        let added: Vec<String> = self
            .list_connections()
            .unwrap_or_default()
            .iter()
            .filter_map(|c| server_address(&c.base_url))
            .collect();
        let probes = candidates
            .iter()
            .filter(|c| server_address(c.base_url).is_some_and(|a| !added.contains(&a)))
            .map(|c| probe_local_server(&self.http, c));
        futures_util::future::join_all(probes)
            .await
            .into_iter()
            .flatten()
            .collect()
    }

    /// The apps among `installed` whose server answers at none of their
    /// `candidates` (decision 0035). Added connections are checked too, so Start
    /// stays on offer for a server added earlier and now off.
    pub async fn stopped_local_apps(
        &self,
        installed: &[LocalApp],
        candidates: &[LocalCandidate<'_>],
    ) -> Vec<LocalApp> {
        let checks = installed.iter().map(|app| async move {
            let probes = candidates
                .iter()
                .filter(|c| app.presets().contains(&c.preset))
                .map(|c| probe_local_server(&self.http, c));
            let answered = futures_util::future::join_all(probes).await.iter().any(Option::is_some);
            (!answered).then_some(*app)
        });
        futures_util::future::join_all(checks).await.into_iter().flatten().collect()
    }

    pub fn list_connections(&self) -> Result<Vec<ConnectionView>, AppError> {
        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let rows = list_connections(&db)?;
        Ok(rows.into_iter().map(ConnectionView::from).collect())
    }

    pub async fn test_connection(&self, id: u32) -> Result<(), AppError> {
        let row = {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            get_connection(&db, id)?.ok_or(AppError::NotFound)?
        };

        let key = self.key_for(&row)?;
        let prov = provider(row.kind, self.http.for_url(&row.base_url), row.base_url, key);
        let test_res = prov.test_connection().await;
        let now = now_secs();
        let ok = test_res.is_ok();

        {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            record_test(&db, id, ok, now)?;
        }

        test_res?;
        Ok(())
    }

    pub async fn available_models(&self, id: u32) -> Result<Vec<ModelInfo>, AppError> {
        let row = {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            get_connection(&db, id)?.ok_or(AppError::NotFound)?
        };

        let key = self.key_for(&row)?;
        let prov = provider(row.kind, self.http.for_url(&row.base_url), row.base_url, key);
        let models = prov.list_models().await?;
        Ok(models)
    }

    pub async fn replace_key(&self, id: u32, api_key: String) -> Result<ConnectionView, AppError> {
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(AppError::InvalidInput {
                message: "key cannot be empty".to_string(),
            });
        }

        let row = {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            get_connection(&db, id)?.ok_or(AppError::NotFound)?
        };

        let new_secret_key = SecretString::from(api_key.to_string());
        let prov = provider(
            row.kind,
            self.http.for_url(&row.base_url),
            row.base_url.clone(),
            new_secret_key.clone(),
        );
        prov.test_connection().await?;

        if let Err(e) = self.secrets.set(id, &new_secret_key) {
            return Err(match e {
                SecretError::Unavailable(m) => AppError::Keychain { message: m },
                SecretError::NotFound => AppError::Keychain {
                    message: "failed to store key".to_string(),
                },
            });
        }

        let hint = key_hint(&new_secret_key);
        let now = now_secs();
        {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            update_key_hint(&db, id, &hint)?;
            record_test(&db, id, true, now)?;
        }

        Ok(ConnectionView {
            id,
            kind: row.kind,
            label: row.label,
            base_url: row.base_url,
            key_hint: hint,
            last_tested_at: Some(now),
            last_test_ok: Some(true),
        })
    }

    pub fn delete_connection(&self, id: u32) -> Result<(), AppError> {
        let row = {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            get_connection(&db, id)?.ok_or(AppError::NotFound)?
        };

        if row.kind == ConnectionKind::Ollama {
            return Err(AppError::InvalidInput {
                message: "Ollama is managed on the Local panel.".to_string(),
            });
        }

        // A server added without a key has no entry to remove, and may be on a computer
        // with no keychain. Still tried: an older short key left no hint behind.
        if let Err(e) = self.secrets.delete(id)
            && !keyless(row.kind, &row.base_url, &row.key_hint)
        {
            return Err(match e {
                SecretError::Unavailable(m) => AppError::Keychain { message: m },
                SecretError::NotFound => AppError::NotFound,
            });
        }

        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let deleted = delete_connection(&db, id)?;
        if !deleted {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    pub fn set_models(&self, connection_id: u32, models: Vec<ModelInfo>) -> Result<(), AppError> {
        let mut db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let row = get_connection(&db, connection_id)?;
        if row.is_none() {
            return Err(AppError::NotFound);
        }
        set_models(&mut db, connection_id, &models)?;
        Ok(())
    }

    pub fn chat_models(&self) -> Result<Vec<ChatModel>, AppError> {
        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let rows = list_chat_models(&db)?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let is_local = r.connection_kind == ConnectionKind::Ollama;
                let context_tokens = if is_local {
                    Some(local_num_ctx(r.num_ctx, r.context_window))
                } else {
                    r.context_window
                };
                ChatModel {
                    connection_id: r.connection_id,
                    connection_label: r.connection_label,
                    model_id: r.model_id,
                    display_name: r.display_name,
                    is_default: r.is_default,
                    supports_tools: r.supports_tools,
                    supports_vision: r.supports_vision,
                    is_local,
                    context_tokens,
                    effort: Effort::from_str_opt(r.effort.as_deref()),
                    effort_support: EffortSupport::from_str_opt(r.effort_support.as_deref()),
                }
            })
            .collect())
    }

    pub fn set_default_model(&self, connection_id: u32, model_id: String) -> Result<(), AppError> {
        let mut db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let ok = set_default_model(&mut db, connection_id, &model_id)?;
        if !ok {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    /// The user's answer to "reads images" for a cloud model; Ollama reports its own.
    pub fn set_model_vision(
        &self,
        connection_id: u32,
        model_id: String,
        supports: Option<bool>,
    ) -> Result<(), AppError> {
        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let row = get_connection(&db, connection_id)?.ok_or(AppError::NotFound)?;
        if row.kind == ConnectionKind::Ollama {
            return Err(AppError::InvalidInput {
                message: "Ollama reports whether a local model reads images.".to_string(),
            });
        }
        if !crate::db::connections::set_supports_vision(&db, connection_id, &model_id, supports)? {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    /// The user's effort level for a model; works for every connection kind.
    pub fn set_model_effort(
        &self,
        connection_id: u32,
        model_id: String,
        effort: Option<Effort>,
    ) -> Result<(), AppError> {
        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let support = match db.query_row(
            "SELECT effort_support FROM models WHERE connection_id = ?1 AND model_id = ?2",
            rusqlite::params![connection_id, model_id],
            |r| r.get::<_, Option<String>>(0),
        ) {
            Ok(s) => s,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(AppError::NotFound),
            Err(e) => {
                return Err(AppError::Storage {
                    message: e.to_string(),
                })
            }
        };
        if effort.is_some()
            && EffortSupport::from_str_opt(support.as_deref()) == Some(EffortSupport::None)
        {
            return Err(AppError::InvalidInput {
                message: "This model doesn't take an effort level.".to_string(),
            });
        }
        crate::db::connections::set_effort(&db, connection_id, &model_id, effort.map(Effort::as_str))?;
        Ok(())
    }

    /// After a reply the provider ignored the effort: remember the model takes none.
    /// Runs after the reply, so a storage error is dropped.
    pub fn mark_effort_ignored(&self, connection_id: u32, model_id: &str) {
        let Ok(db) = self.db.lock() else { return };
        let _ = crate::db::connections::set_effort(&db, connection_id, model_id, None);
        let _ = crate::db::connections::set_effort_support(
            &db,
            connection_id,
            model_id,
            Some(EffortSupport::None.as_str()),
        );
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        crate::db::settings::get(&conn, key).map_err(AppError::from)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        crate::db::settings::set(&conn, key, value).map_err(AppError::from)
    }

    /// The coding agents the user saved (decision 0044), oldest first.
    pub fn custom_harnesses(&self) -> Result<Vec<CustomHarness>, AppError> {
        let json = self.setting(CUSTOM_KEY)?.unwrap_or_default();
        Ok(serde_json::from_str(&json).unwrap_or_default())
    }

    fn save_custom_harnesses(&self, list: &[CustomHarness]) -> Result<(), AppError> {
        let json = serde_json::to_string(list).map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        self.set_setting(CUSTOM_KEY, &json)
    }

    pub fn add_custom_harness(&self, name: &str, command: &str) -> Result<(), AppError> {
        let mut list = self.custom_harnesses()?;
        let entry = check_custom(name, command, &list)
            .map_err(|message| AppError::InvalidInput { message })?;
        list.push(entry);
        self.save_custom_harnesses(&list)
    }

    pub fn remove_custom_harness(&self, name: &str) -> Result<(), AppError> {
        let mut list = self.custom_harnesses()?;
        list.retain(|h| h.name != name);
        self.save_custom_harnesses(&list)
    }

    pub fn get_settings(&self) -> Result<AppSettings, AppError> {
        let theme_str = self.setting("theme")?;
        let keep_alive_str = self.setting("keep_alive")?;
        Ok(AppSettings {
            theme: Theme::from_str_opt(theme_str.as_deref()),
            keep_alive: KeepAlive::from_str_opt(keep_alive_str.as_deref()),
            check_updates_at_start: self.setting("check_updates_at_start")?.as_deref()
                != Some("false"),
            custom_instructions: self.setting(CUSTOM_INSTRUCTIONS_KEY)?.unwrap_or_default(),
            text_size: TextSize::from_str_opt(self.setting("text_size")?.as_deref()),
            zoom: self
                .setting("zoom")?
                .and_then(|stored| stored.parse().ok())
                .filter(|percent| ZOOM_RANGE.contains(percent))
                .unwrap_or(100),
        })
    }

    pub fn set_check_updates(&self, enabled: bool) -> Result<(), AppError> {
        self.set_setting("check_updates_at_start", if enabled { "true" } else { "false" })
    }

    pub fn set_custom_instructions(&self, text: &str) -> Result<(), AppError> {
        let text = text.trim();
        let invalid = |message: String| Err(AppError::InvalidInput { message });
        if text.chars().count() > crate::instructions::CUSTOM_LIMIT {
            return invalid(format!(
                "Keep your instructions under {} characters.",
                crate::instructions::CUSTOM_LIMIT
            ));
        }
        if crate::instructions::has_hidden(text) {
            return invalid("Your instructions have hidden characters. Remove them and save again.".to_string());
        }
        self.set_setting(CUSTOM_INSTRUCTIONS_KEY, text)
    }

    pub fn set_theme(&self, theme: Theme) -> Result<(), AppError> {
        self.set_setting("theme", theme.as_str())
    }

    pub fn set_keep_alive(&self, keep_alive: KeepAlive) -> Result<(), AppError> {
        self.set_setting("keep_alive", keep_alive.as_str())
    }

    pub fn set_text_size(&self, text_size: TextSize) -> Result<(), AppError> {
        self.set_setting("text_size", text_size.as_str())
    }

    pub fn set_zoom(&self, percent: u16) -> Result<(), AppError> {
        if !ZOOM_RANGE.contains(&percent) {
            return Err(AppError::InvalidInput {
                message: "Zoom goes from 50% to 200%.".to_string(),
            });
        }
        self.set_setting("zoom", &percent.to_string())
    }

    pub fn ensure_ollama_connection(&self) -> Result<u32, AppError> {
        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let connections = list_connections(&db)?;
        if let Some(c) = connections.iter().find(|c| c.kind == ConnectionKind::Ollama) {
            return Ok(c.id);
        }
        let now = now_secs();
        let id = insert_connection(
            &db,
            ConnectionKind::Ollama,
            "Ollama (local)",
            &self.ollama_url,
            "",
            now,
        )?;
        Ok(id)
    }

    pub async fn sync_local_models(&self) -> Result<(), AppError> {
        let ollama_id = self.ensure_ollama_connection()?;
        let ollama = self.ollama();
        let tags = ollama.tags().await?;
        let mut models = Vec::with_capacity(tags.len());
        let mut vision = Vec::with_capacity(tags.len());
        for tag in tags {
            let details = ollama.show(&tag.name).await.ok();
            if details.as_ref().is_some_and(|d| d.embedding_only) {
                continue; // can't chat, so it stays out of the picker
            }
            let (supports_tools, context_window, effort_support) = match &details {
                Some(d) => (
                    Some(d.supports_tools),
                    d.context_length,
                    d.effort_support.map(|e| e.as_str().to_string()),
                ),
                None => (None, None, None),
            };
            vision.push((tag.name.clone(), details.and_then(|d| d.supports_vision)));
            models.push(ModelInfo {
                id: tag.name.clone(),
                display_name: tag.name,
                supports_tools,
                context_window,
                effort_support,
            });
        }
        self.set_models(ollama_id, models)?;
        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        for (model_id, supports) in vision {
            crate::db::connections::set_supports_vision(&db, ollama_id, &model_id, supports)?;
        }
        Ok(())
    }

    pub fn model_options(&self, connection_id: u32, model_id: &str) -> LocalOptions {
        let db = match self.db.lock() {
            Ok(d) => d,
            Err(_) => return LocalOptions::default(),
        };
        let row = match get_connection(&db, connection_id) {
            Ok(Some(r)) => r,
            _ => return LocalOptions::default(),
        };
        let effort_row: rusqlite::Result<(Option<String>, Option<String>)> = db.query_row(
            "SELECT effort, effort_support FROM models WHERE connection_id = ?1 AND model_id = ?2",
            rusqlite::params![connection_id, model_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        let (effort, effort_support) = match effort_row {
            Ok((e, s)) => (
                Effort::from_str_opt(e.as_deref()),
                EffortSupport::from_str_opt(s.as_deref()),
            ),
            Err(_) => (None, None),
        };
        if row.kind != ConnectionKind::Ollama {
            return LocalOptions {
                effort,
                effort_support,
                ..Default::default()
            };
        }
        let query_res: rusqlite::Result<(Option<i64>, Option<i64>)> = db.query_row(
            "SELECT num_ctx, context_window FROM models WHERE connection_id = ?1 AND model_id = ?2",
            rusqlite::params![connection_id, model_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        let (num_ctx_val, context_window_val) = match query_res {
            Ok((nc, cw)) => (nc.map(|v| v as u32), cw.map(|v| v as u32)),
            Err(_) => (None, None),
        };
        let keep_alive_str = crate::db::settings::get(&db, "keep_alive").ok().flatten();
        let keep_alive = KeepAlive::from_str_opt(keep_alive_str.as_deref()).seconds();
        LocalOptions {
            num_ctx: Some(local_num_ctx(num_ctx_val, context_window_val)),
            keep_alive,
            effort,
            effort_support,
        }
    }

    /// Whether the model is known to read images; None when nobody has said (cloud models).
    pub fn supports_vision(&self, connection_id: u32, model_id: &str) -> Option<bool> {
        let db = self.db.lock().ok()?;
        db.query_row(
            "SELECT supports_vision FROM models WHERE connection_id = ?1 AND model_id = ?2",
            rusqlite::params![connection_id, model_id],
            |r| r.get::<_, Option<i64>>(0),
        )
        .ok()
        .flatten()
        .map(|v| v != 0)
    }

    pub fn context_tokens(&self, connection_id: u32, model_id: &str) -> Option<u32> {
        let db = match self.db.lock() {
            Ok(d) => d,
            Err(_) => return None,
        };
        let query_res: rusqlite::Result<(String, Option<i64>, Option<i64>)> = db.query_row(
            "SELECT c.kind, m.num_ctx, m.context_window
             FROM models m
             JOIN connections c ON m.connection_id = c.id
             WHERE m.connection_id = ?1 AND m.model_id = ?2",
            rusqlite::params![connection_id, model_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        match query_res {
            Ok((kind_str, num_ctx, context_window)) => {
                let kind = ConnectionKind::from_db(&kind_str).unwrap_or(ConnectionKind::OpenaiCompat);
                if kind == ConnectionKind::Ollama {
                    Some(local_num_ctx(
                        num_ctx.map(|v| v as u32),
                        context_window.map(|w| w as u32),
                    ))
                } else {
                    context_window.map(|w| w as u32)
                }
            }
            Err(_) => None,
        }
    }

    pub fn set_model_context(&self, model_id: &str, num_ctx: u32) -> Result<(), AppError> {
        let db = self.db.lock().map_err(|e| AppError::Storage {
            message: e.to_string(),
        })?;
        let row_opt: Option<(u32, String, Option<i64>)> = db
            .query_row(
                "SELECT m.connection_id, c.kind, m.context_window
                 FROM models m
                 JOIN connections c ON m.connection_id = c.id
                 WHERE m.model_id = ?1
                 ORDER BY (c.kind = 'ollama') DESC, m.id
                 LIMIT 1",
                rusqlite::params![model_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;

        let (conn_id, kind_str, context_window) = row_opt.ok_or(AppError::NotFound)?;
        let kind = ConnectionKind::from_db(&kind_str).unwrap_or(ConnectionKind::OpenaiCompat);
        if kind != ConnectionKind::Ollama {
            return Err(AppError::InvalidInput {
                message: "Context length can only be set on local Ollama models.".to_string(),
            });
        }

        if num_ctx < 2048 {
            return Err(AppError::InvalidInput {
                message: "Context must be at least 2,048 tokens.".to_string(),
            });
        }

        if let Some(max) = context_window {
            let max = max as u32;
            if num_ctx > max {
                return Err(AppError::InvalidInput {
                    message: format!("Context cannot exceed the model's maximum of {} tokens.", max),
                });
            }
        }

        db.execute(
            "UPDATE models SET num_ctx = ?1 WHERE connection_id = ?2 AND model_id = ?3",
            rusqlite::params![num_ctx as i64, conn_id, model_id],
        )?;

        Ok(())
    }

    /// The model a harness should run (decision 0042): a cloud model as it is,
    /// a local one as its copy with a big enough context, made now.
    pub async fn prepare_harness_model(&self, name: &str) -> Result<String, AppError> {
        check_model_name(name)?;
        if is_cloud(name) {
            return Ok(name.to_string());
        }
        let ollama = self.ollama();
        let max = ollama.show(name).await?.context_length;
        let ollama_id = self.ensure_ollama_connection()?;
        let set: Option<u32> = self
            .db_conn()?
            .query_row(
                "SELECT num_ctx FROM models WHERE connection_id = ?1 AND model_id = ?2",
                rusqlite::params![ollama_id, name],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let Some(num_ctx) = context(set, max) else {
            return Err(AppError::InvalidInput {
                message: format!(
                    "{name} can hold only {} tokens. Coding agents need at least 32,768.",
                    max.unwrap_or_default()
                ),
            });
        };
        let copy = copy_name(name);
        ollama.create_copy(name, &copy, num_ctx).await?;
        Ok(copy)
    }

    /// Deletes a downloaded model, then resyncs the picker.
    pub async fn delete_local_model(&self, name: &str) -> Result<(), AppError> {
        check_model_name(name)?;
        self.ollama().delete(name).await?;
        // Its harness copy goes too. Usually there is none, so an error says nothing.
        let _ = self.ollama().delete(&copy_name(name)).await;
        let _ = self.sync_local_models().await;
        Ok(())
    }

    /// Unloads a model from memory ("Free memory").
    pub async fn unload_local_model(&self, name: &str) -> Result<(), AppError> {
        check_model_name(name)?;
        self.ollama().unload(name).await?;
        // Its harness copy is freed too. Usually there is none, so an error says nothing.
        let _ = self.ollama().unload(&copy_name(name)).await;
        Ok(())
    }

    pub async fn local_models(&self) -> Result<Vec<LocalModelView>, AppError> {
        let ollama = self.ollama();
        let tags = ollama.tags().await?;
        let loaded = ollama.loaded().await.unwrap_or_default();
        let ollama_id = self.ensure_ollama_connection()?;

        struct DbModelInfo {
            model_id: String,
            supports_tools: Option<bool>,
            context_window: Option<u32>,
            num_ctx: Option<u32>,
        }

        let rows: Vec<DbModelInfo> = {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            let mut stmt = db.prepare(
                "SELECT model_id, supports_tools, context_window, num_ctx FROM models WHERE connection_id = ?1",
            )?;
            let mapped = stmt.query_map(rusqlite::params![ollama_id], |r| {
                let model_id: String = r.get(0)?;
                let st: Option<i64> = r.get(1)?;
                let cw: Option<i64> = r.get(2)?;
                let nc: Option<i64> = r.get(3)?;
                Ok(DbModelInfo {
                    model_id,
                    supports_tools: st.map(|v| v != 0),
                    context_window: cw.map(|v| v as u32),
                    num_ctx: nc.map(|v| v as u32),
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let mut result = Vec::with_capacity(tags.len());
        for tag in tags {
            // A harness holds the model under its copy's name.
            let copy = copy_name(&tag.name);
            let loaded_entry = loaded
                .iter()
                .find(|l| l.name == tag.name || l.name == copy)
                .cloned();
            let db_info = rows.iter().find(|r| r.model_id == tag.name);
            let (supports_tools, context_length, num_ctx) = match db_info {
                Some(r) => (
                    r.supports_tools,
                    r.context_window,
                    local_num_ctx(r.num_ctx, r.context_window),
                ),
                None => (None, None, local_num_ctx(None, None)),
            };

            result.push(LocalModelView {
                name: tag.name,
                size_mb: tag.size_mb,
                parameter_size: tag.parameter_size,
                quantization: tag.quantization,
                loaded: loaded_entry,
                supports_tools,
                context_length,
                num_ctx,
            });
        }

        Ok(result)
    }

    pub fn provider_for(&self, connection_id: u32) -> Result<Box<dyn ModelProvider>, AppError> {
        let row = {
            let db = self.db.lock().map_err(|e| AppError::Storage {
                message: e.to_string(),
            })?;
            get_connection(&db, connection_id)?.ok_or(AppError::NotFound)?
        };

        let key = self.key_for(&row)?;
        Ok(provider(row.kind, self.http.for_url(&row.base_url), row.base_url, key))
    }

    /// The key requests to this connection carry: none for Ollama or for a local
    /// server added without one (decision 0034), otherwise the keychain entry.
    fn key_for(&self, row: &ConnectionRow) -> Result<SecretString, AppError> {
        if row.kind == ConnectionKind::Ollama || keyless(row.kind, &row.base_url, &row.key_hint) {
            return Ok(SecretString::from(String::new()));
        }
        match self.secrets.get(row.id) {
            Ok(k) => Ok(k),
            Err(SecretError::NotFound) => Err(AppError::KeyMissing),
            Err(SecretError::Unavailable(m)) => Err(AppError::Keychain { message: m }),
        }
    }

    /// Where a coding agent's requests for `model` go, with the connection's key, and
    /// the model's context window if the provider said (decision 0045).
    pub fn upstream_for(
        &self,
        connection_id: u32,
        model: &str,
    ) -> Result<(Upstream, Option<u32>), AppError> {
        let row = {
            let db = self.db_conn()?;
            get_connection(&db, connection_id)?.ok_or(AppError::NotFound)?
        };
        if row.kind == ConnectionKind::Ollama {
            return Err(AppError::InvalidInput {
                message: "Open an Ollama model from the Ollama panel.".to_string(),
            });
        }
        let upstream = Upstream {
            kind: row.kind,
            host: Host::of(&row.base_url),
            key: self.key_for(&row)?,
            base_url: row.base_url,
        };
        Ok((upstream, self.context_tokens(connection_id, model)))
    }

    pub async fn stream(
        &self,
        connection_id: u32,
        model_id: String,
        messages: Vec<ChatMessage>,
        images: Vec<Vec<ImageInput>>,
        out: Channel<ChatEvent>,
        cancel: CancellationToken,
    ) -> Result<Usage, AppError> {
        let prov = self.provider_for(connection_id)?;
        let local = self.model_options(connection_id, &model_id);
        let reply = prov
            .stream_chat(
                ChatRequest {
                    model: model_id,
                    messages: messages.into(),
                    images: images.into(),
                    tools: vec![],
                    rounds: vec![],
                    local,
                },
                out,
                cancel,
            )
            .await?;
        Ok(reply.usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_round_trip_and_an_unknown_one_is_dark() {
        for theme in [
            Theme::Dark,
            Theme::Light,
            Theme::System,
            Theme::Glass,
            Theme::Soft,
            Theme::Cyber,
            Theme::Elegant,
        ] {
            assert_eq!(Theme::from_str_opt(Some(theme.as_str())), theme);
        }
        // A name from a newer version, or a typo, starts the app in Dark.
        assert_eq!(Theme::from_str_opt(Some("neon")), Theme::Dark);
        assert_eq!(Theme::from_str_opt(None), Theme::Dark);
    }

    #[test]
    fn keep_alive_seconds_table() {
        assert_eq!(KeepAlive::OllamaDefault.seconds(), None);
        assert_eq!(KeepAlive::FiveMinutes.seconds(), Some(300));
        assert_eq!(KeepAlive::ThirtyMinutes.seconds(), Some(1800));
        assert_eq!(KeepAlive::OneHour.seconds(), Some(3600));
        assert_eq!(KeepAlive::UntilFreed.seconds(), Some(-1));
        assert_eq!(KeepAlive::AfterEachReply.seconds(), Some(0));
    }
}
