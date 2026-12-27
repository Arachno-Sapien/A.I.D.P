use crate::connections::{AppError, AppSettings, KeepAlive, Services, TextSize, Theme};
use tauri::State;

#[tauri::command]
#[specta::specta]
pub fn get_settings(services: State<'_, Services>) -> Result<AppSettings, AppError> {
    services.get_settings()
}

#[tauri::command]
#[specta::specta]
pub fn set_theme(services: State<'_, Services>, theme: Theme) -> Result<(), AppError> {
    services.set_theme(theme)
}

#[tauri::command]
#[specta::specta]
pub fn set_keep_alive(
    services: State<'_, Services>,
    keep_alive: KeepAlive,
) -> Result<(), AppError> {
    services.set_keep_alive(keep_alive)
}

#[tauri::command]
#[specta::specta]
pub fn set_text_size(services: State<'_, Services>, text_size: TextSize) -> Result<(), AppError> {
    services.set_text_size(text_size)
}

/// Saves the zoom (which checks it), then zooms the window.
#[tauri::command]
#[specta::specta]
pub fn set_zoom(
    window: tauri::WebviewWindow,
    services: State<'_, Services>,
    percent: u16,
) -> Result<(), AppError> {
    services.set_zoom(percent)?;
    window
        .set_zoom(f64::from(percent) / 100.0)
        .map_err(|e| AppError::InvalidInput {
            message: format!("Couldn't change the zoom: {e}"),
        })
}

#[tauri::command]
#[specta::specta]
pub fn set_check_updates(services: State<'_, Services>, enabled: bool) -> Result<(), AppError> {
    services.set_check_updates(enabled)
}

#[tauri::command]
#[specta::specta]
pub fn set_custom_instructions(
    services: State<'_, Services>,
    text: String,
) -> Result<(), AppError> {
    services.set_custom_instructions(&text)
}

