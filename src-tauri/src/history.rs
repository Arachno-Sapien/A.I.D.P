use crate::connections::{now_secs, AppError, Services};
use crate::db;
use crate::gateway::Role;
use crate::tools::run::is_hidden;
use crate::workspace::paths::is_windows_device;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: u32,
    pub title: String,
    pub workspace_path: Option<String>,
    pub updated_at: u32,
    pub pinned: bool,
    pub archived: bool,
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewMessage {
    pub role: Role,
    pub content_parts: String,
    pub model_ref: Option<String>,
    pub model_name: Option<String>,
    pub status: String,
    pub error_kind: Option<String>,
    pub tokens_in: Option<u32>,
    pub tokens_out: Option<u32>,
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    pub id: u32,
    pub role: Role,
    pub content_parts: String,
    pub model_ref: Option<String>,
    pub model_name: Option<String>,
    pub status: String,
    pub error_kind: Option<String>,
    pub tokens_in: Option<u32>,
    pub tokens_out: Option<u32>,
    pub created_at: u32,
}

pub fn extract_title(first_text: &str) -> String {
    for line in first_text.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().count() <= 60 {
                return trimmed.to_string();
            }
            return trimmed.chars().take(60).collect();
        }
    }
    "New chat".to_string()
}

/// A file name for a chat's export. The title is the user's or a model's words, so
/// only what every system takes in a name is kept.
pub fn export_file_name(title: &str) -> String {
    let kept: String = title
        .chars()
        .filter(|&c| !r#"/\:*?"<>|"#.contains(c) && !c.is_control() && !is_hidden(c))
        .collect();
    let edge = |c: char| c == '.' || c.is_whitespace();
    // 60 characters is at most 240 bytes, within every system's limit for a name.
    let short: String = kept.trim_start_matches(edge).chars().take(60).collect();
    let name = short.trim_end_matches(edge);
    if name.is_empty() || is_windows_device(name) {
        "chat.md".to_string()
    } else {
        format!("{name}.md")
    }
}

impl Services {
    pub fn create_conversation(
        &self,
        first_text: &str,
        workspace_path: Option<String>,
    ) -> Result<Conversation, AppError> {
        let title = extract_title(first_text);
        let now = now_secs();
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        let id =
            db::conversations::insert_conversation(&conn, &title, workspace_path.as_deref(), now)?;
        Ok(Conversation {
            id,
            title,
            workspace_path,
            updated_at: now,
            pinned: false,
            archived: false,
        })
    }

    pub fn conversations(
        &self,
        workspace_path: Option<String>,
    ) -> Result<Vec<Conversation>, AppError> {
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        let rows = db::conversations::list_conversations(&conn, workspace_path.as_deref())?;
        Ok(rows
            .into_iter()
            .map(|r| Conversation {
                id: r.id,
                title: r.title,
                workspace_path: r.workspace_path,
                updated_at: r.updated_at,
                pinned: r.pinned,
                archived: r.archived,
            })
            .collect())
    }

    pub fn set_conversation_pinned(&self, id: u32, pinned: bool) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        let updated = db::conversations::set_pinned(&conn, id, pinned)?;
        if !updated {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    pub fn set_conversation_archived(&self, id: u32, archived: bool) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        let updated = db::conversations::set_archived(&conn, id, archived)?;
        if !updated {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    /// The attachment IDs among `ids` that a stored message still refers to.
    pub fn attachments_in_use(
        &self,
        ids: &[String],
    ) -> Result<std::collections::HashSet<String>, AppError> {
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        Ok(db::conversations::attachments_in_use(&conn, ids)?)
    }

    pub fn delete_conversation(&self, id: u32) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        let deleted = db::conversations::delete_conversation(&conn, id)?;
        if !deleted {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    /// Removes a message and the ones after it, only from its own chat.
    pub fn delete_messages_from(
        &self,
        conversation_id: u32,
        message_id: u32,
    ) -> Result<(), AppError> {
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        if !db::conversations::delete_messages_from(&conn, conversation_id, message_id)? {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    pub fn messages(&self, conversation_id: u32) -> Result<Vec<StoredMessage>, AppError> {
        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;
        let rows = db::conversations::list_messages(&conn, conversation_id)?;
        Ok(rows
            .into_iter()
            .map(|r| StoredMessage {
                id: r.id,
                role: Role::from_db(&r.role).unwrap_or(Role::User),
                content_parts: r.content_parts,
                model_ref: r.model_ref,
                model_name: r.model_name,
                status: r.status,
                error_kind: r.error_kind,
                tokens_in: r.tokens_in,
                tokens_out: r.tokens_out,
                created_at: r.created_at,
            })
            .collect())
    }

    pub fn append_message(
        &self,
        conversation_id: u32,
        message: NewMessage,
    ) -> Result<u32, AppError> {
        if message.status != "complete" && message.status != "stopped" && message.status != "error" {
            return Err(AppError::InvalidInput {
                message: format!("invalid message status: '{}'", message.status),
            });
        }

        let conn = self.db.lock().map_err(|_| AppError::Storage {
            message: "database lock poisoned".to_string(),
        })?;

        if !db::conversations::conversation_exists(&conn, conversation_id)? {
            return Err(AppError::NotFound);
        }

        let now = now_secs();
        let id = db::conversations::insert_message(&conn, conversation_id, &message, now)?;
        Ok(id)
    }
}
