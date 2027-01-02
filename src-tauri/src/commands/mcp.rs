use crate::connections::{AppError, Services};
use crate::mcp::hub::Hub;
use crate::mcp::ServerConfig;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub fn list_mcp_servers(services: State<'_, Services>) -> Result<Vec<ServerConfig>, AppError> {
    services.mcp_servers()
}

#[tauri::command]
#[specta::specta]
pub fn add_mcp_server(
    services: State<'_, Services>,
    name: String,
    command: String,
) -> Result<ServerConfig, AppError> {
    services.add_mcp_server(&name, &command)
}

#[tauri::command]
#[specta::specta]
pub async fn set_mcp_server_enabled(
    services: State<'_, Services>,
    hub: State<'_, Hub>,
    id: u32,
    enabled: bool,
) -> Result<(), AppError> {
    // Saved first, so an agent run either reads the change or meets it in the hub.
    services.set_mcp_server_enabled(id, enabled)?;
    if enabled {
        hub.turn_on(id);
    } else {
        hub.stop(id).await;
    }
    Ok(())
}

/// Read when an agent run starts, so a change applies from the next task.
#[tauri::command]
#[specta::specta]
pub fn set_mcp_server_auto_approve(
    services: State<'_, Services>,
    id: u32,
    on: bool,
) -> Result<(), AppError> {
    services.set_mcp_server_auto_approve(id, on)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_mcp_server(
    services: State<'_, Services>,
    hub: State<'_, Hub>,
    id: u32,
) -> Result<(), AppError> {
    let config = find(&services, id)?;
    hub.remove(&config).await.map_err(invalid)?;
    services.delete_mcp_server(id)
}

#[tauri::command]
#[specta::specta]
pub async fn test_mcp_server(
    services: State<'_, Services>,
    hub: State<'_, Hub>,
    id: u32,
) -> Result<Vec<String>, AppError> {
    let config = find(&services, id)?;
    hub.test(&config).await.map_err(|e| invalid(e.to_string()))
}

fn find(services: &Services, id: u32) -> Result<ServerConfig, AppError> {
    let mut servers = services.mcp_servers()?.into_iter();
    servers.find(|s| s.id == id).ok_or(AppError::NotFound)
}

fn invalid(message: String) -> AppError {
    AppError::InvalidInput { message }
}

/// Signs the user in to an online server in their browser (decision 0039). Returns when
/// they have finished; `cancel_mcp_test` ends it early.
#[tauri::command]
#[specta::specta]
pub async fn sign_in_mcp_server(
    services: State<'_, Services>,
    hub: State<'_, Hub>,
    id: u32,
) -> Result<(), AppError> {
    let config = find(&services, id)?;
    hub.sign_in(&config, crate::mcp::oauth::open_in_browser).await.map_err(invalid)
}

/// Keeps a token the user made at the service. No command returns it.
#[tauri::command]
#[specta::specta]
pub async fn set_mcp_server_token(
    services: State<'_, Services>,
    hub: State<'_, Hub>,
    id: u32,
    token: String,
) -> Result<(), AppError> {
    let config = find(&services, id)?;
    hub.use_token(&config, &token).await.map_err(invalid)
}

#[tauri::command]
#[specta::specta]
pub async fn sign_out_mcp_server(hub: State<'_, Hub>, id: u32) -> Result<(), AppError> {
    hub.sign_out(id).await.map_err(invalid)
}

/// Cancel in Settings: ends the Test or sign-in of server `id` in flight, if any.
#[tauri::command]
#[specta::specta]
pub fn cancel_mcp_test(hub: State<'_, Hub>, id: u32) {
    hub.cancel_test(id);
}

