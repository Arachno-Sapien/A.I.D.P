use crate::connections::{
    AddedConnection, AppError, ChatModel, ConnectionView, LocalServer, NewConnection, Services,
    LOCAL_SERVERS,
};
use crate::gateway::{Effort, ModelInfo};
use tauri::State;

#[tauri::command]
#[specta::specta]
pub fn list_connections(services: State<'_, Services>) -> Result<Vec<ConnectionView>, AppError> {
    services.list_connections()
}

/// LM Studio, LM Studio Bionic or Jan running on this computer and not yet added.
#[tauri::command]
#[specta::specta]
pub async fn detect_local_servers(services: State<'_, Services>) -> Result<Vec<LocalServer>, AppError> {
    Ok(services.detect_local_servers(&LOCAL_SERVERS).await)
}

#[tauri::command]
#[specta::specta]
pub async fn add_connection(
    services: State<'_, Services>,
    input: NewConnection,
) -> Result<AddedConnection, AppError> {
    services.add_connection(input).await
}

#[tauri::command]
#[specta::specta]
pub async fn test_connection(services: State<'_, Services>, id: u32) -> Result<(), AppError> {
    services.test_connection(id).await
}

#[tauri::command]
#[specta::specta]
pub async fn available_models(
    services: State<'_, Services>,
    id: u32,
) -> Result<Vec<ModelInfo>, AppError> {
    services.available_models(id).await
}

#[tauri::command]
#[specta::specta]
pub async fn replace_key(
    services: State<'_, Services>,
    id: u32,
    api_key: String,
) -> Result<ConnectionView, AppError> {
    services.replace_key(id, api_key).await
}

#[tauri::command]
#[specta::specta]
pub fn delete_connection(services: State<'_, Services>, id: u32) -> Result<(), AppError> {
    services.delete_connection(id)
}

#[tauri::command]
#[specta::specta]
pub fn set_models(
    services: State<'_, Services>,
    connection_id: u32,
    models: Vec<ModelInfo>,
) -> Result<(), AppError> {
    services.set_models(connection_id, models)
}

#[tauri::command]
#[specta::specta]
pub fn chat_models(services: State<'_, Services>) -> Result<Vec<ChatModel>, AppError> {
    services.chat_models()
}

#[tauri::command]
#[specta::specta]
pub fn set_default_model(
    services: State<'_, Services>,
    connection_id: u32,
    model_id: String,
) -> Result<(), AppError> {
    services.set_default_model(connection_id, model_id)
}


#[tauri::command]
#[specta::specta]
pub fn set_model_vision(
    services: State<'_, Services>,
    connection_id: u32,
    model_id: String,
    supports: Option<bool>,
) -> Result<(), AppError> {
    services.set_model_vision(connection_id, model_id, supports)
}

#[tauri::command]
#[specta::specta]
pub fn set_model_effort(
    services: State<'_, Services>,
    connection_id: u32,
    model_id: String,
    effort: Option<Effort>,
) -> Result<(), AppError> {
    services.set_model_effort(connection_id, model_id, effort)
}
