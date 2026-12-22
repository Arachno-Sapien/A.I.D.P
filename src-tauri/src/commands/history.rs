use crate::attachments::AttachmentStore;
use crate::connections::{AppError, Services};
use crate::history::{Conversation, NewMessage, StoredMessage};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
#[specta::specta]
pub fn list_conversations(
    services: State<'_, Services>,
    workspace_path: Option<String>,
) -> Result<Vec<Conversation>, AppError> {
    services.conversations(workspace_path)
}

#[tauri::command]
#[specta::specta]
pub fn create_conversation(
    services: State<'_, Services>,
    first_text: String,
    workspace_path: Option<String>,
) -> Result<Conversation, AppError> {
    services.create_conversation(&first_text, workspace_path)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_conversation(
    app: AppHandle,
    services: State<'_, Services>,
    id: u32,
) -> Result<(), AppError> {
    services.delete_conversation(id)?;
    // Files no message refers to any more go too, off the main thread (it walks the
    // folder and scans every message); failing that never fails the delete.
    let _ = tauri::async_runtime::spawn_blocking(move || {
        crate::attachments::remove_unused(
            &app.state::<Services>(),
            &app.state::<AttachmentStore>(),
            crate::attachments::UNUSED_GRACE,
        )
    })
    .await;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn set_conversation_pinned(
    services: State<'_, Services>,
    id: u32,
    pinned: bool,
) -> Result<(), AppError> {
    services.set_conversation_pinned(id, pinned)
}

#[tauri::command]
#[specta::specta]
pub fn set_conversation_archived(
    services: State<'_, Services>,
    id: u32,
    archived: bool,
) -> Result<(), AppError> {
    services.set_conversation_archived(id, archived)
}

#[tauri::command]
#[specta::specta]
pub fn load_messages(
    services: State<'_, Services>,
    conversation_id: u32,
) -> Result<Vec<StoredMessage>, AppError> {
    services.messages(conversation_id)
}

#[tauri::command]
#[specta::specta]
pub fn append_message(
    services: State<'_, Services>,
    conversation_id: u32,
    message: NewMessage,
) -> Result<u32, AppError> {
    services.append_message(conversation_id, message)
}

#[tauri::command]
#[specta::specta]
pub fn delete_messages_from(
    services: State<'_, Services>,
    conversation_id: u32,
    message_id: u32,
) -> Result<(), AppError> {
    services.delete_messages_from(conversation_id, message_id)
}

/// Asks where to save a chat's Markdown and writes it; false when the user cancels.
/// Rust picks and writes, so the UI never sees a path (decision 0047).
#[tauri::command]
#[specta::specta]
pub async fn export_chat(app: AppHandle, name: String, markdown: String) -> Result<bool, AppError> {
    let file = crate::history::export_file_name(&name);
    let failed = |e: String| AppError::InvalidInput {
        message: format!("Couldn't save the file: {e}"),
    };
    // The dialog and the write block: off the main thread.
    tauri::async_runtime::spawn_blocking(move || {
        let dialog = app.dialog().file().set_file_name(file).add_filter("Markdown", &["md"]);
        let Some(picked) = dialog.blocking_save_file() else {
            return Ok(false);
        };
        let path = picked.into_path().map_err(|e| failed(e.to_string()))?;
        std::fs::write(path, markdown).map_err(|e| failed(e.to_string()))?;
        Ok(true)
    })
    .await
    .map_err(|e| failed(e.to_string()))?
}
