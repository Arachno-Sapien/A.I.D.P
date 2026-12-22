use crate::connections::{AppError, Services};
use crate::instructions::{self, ProjectInstructions};
use crate::commands::chat::{ChatState, ChatSurface};
use crate::tools::servers::Servers;

/// The agent's run and its servers belong to the folder they started in. The run
/// stops first, so it can't start a server in the old folder after this.
fn stop_agent(chat: &ChatState, servers: &Servers) {
    chat.stop(ChatSurface::Workspace);
    servers.stop_all();
}
use crate::workspace::files::{DirEntry, FileContent, WriteFile};
use crate::workspace::recent;
use crate::workspace::{WorkspaceError, WorkspaceInfo, WorkspaceState};
use std::path::Path;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

fn io(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io {
        message: e.to_string(),
    }
}

fn storage(e: AppError) -> WorkspaceError {
    match e {
        AppError::Storage { message } => WorkspaceError::Storage { message },
        other => WorkspaceError::Storage {
            message: format!("{other:?}"),
        },
    }
}

fn load_recent(services: &Services) -> Result<Vec<String>, WorkspaceError> {
    let json = services
        .setting(recent::KEY)
        .map_err(storage)?
        .unwrap_or_default();
    Ok(serde_json::from_str(&json).unwrap_or_default())
}

// Recents are a convenience: failing to save them never fails an open.
fn save_recent(services: &Services, list: &[String]) {
    if let Ok(json) = serde_json::to_string(list) {
        let _ = services.set_setting(recent::KEY, &json);
    }
}

#[tauri::command]
#[specta::specta]
pub async fn open_folder(
    app: AppHandle,
    state: State<'_, WorkspaceState>,
    services: State<'_, Services>,
    servers: State<'_, Servers>,
    chat: State<'_, ChatState>,
) -> Result<Option<WorkspaceInfo>, WorkspaceError> {
    let opened = tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = app.dialog().file().blocking_pick_folder() else {
            return Ok(None);
        };
        let path = picked.into_path().map_err(|_| WorkspaceError::NotFound)?;
        crate::workspace::open(&path).map(Some)
    })
    .await
    .map_err(io)??;

    let Some((canonical, info)) = opened else {
        return Ok(None);
    };
    stop_agent(&chat, &servers);
    state.set(canonical);
    if let Ok(list) = load_recent(&services) {
        save_recent(&services, &recent::push(list, info.path.clone()));
    }
    Ok(Some(info))
}

#[tauri::command]
#[specta::specta]
pub fn recent_folders(services: State<'_, Services>) -> Result<Vec<String>, WorkspaceError> {
    load_recent(&services)
}

#[tauri::command]
#[specta::specta]
pub async fn open_recent(
    path: String,
    state: State<'_, WorkspaceState>,
    services: State<'_, Services>,
    servers: State<'_, Servers>,
    chat: State<'_, ChatState>,
) -> Result<WorkspaceInfo, WorkspaceError> {
    let list = load_recent(&services)?;
    if !list.contains(&path) {
        return Err(WorkspaceError::NotFound);
    }

    let target = path.clone();
    let opened =
        tauri::async_runtime::spawn_blocking(move || crate::workspace::open(Path::new(&target)))
            .await
            .map_err(io)?;

    match opened {
        Ok((canonical, info)) => {
            stop_agent(&chat, &servers);
            state.set(canonical);
            save_recent(&services, &recent::push(list, info.path.clone()));
            Ok(info)
        }
        // Only a folder that is gone leaves the list; an offline drive may come back.
        Err(WorkspaceError::NotFound) => {
            let mut updated = list;
            updated.retain(|p| p != &path);
            save_recent(&services, &updated);
            Err(WorkspaceError::NotFound)
        }
        Err(e) => Err(e),
    }
}

#[tauri::command]
#[specta::specta]
pub fn close_folder(
    state: State<'_, WorkspaceState>,
    servers: State<'_, Servers>,
    chat: State<'_, ChatState>,
) -> Result<(), WorkspaceError> {
    stop_agent(&chat, &servers);
    state.clear();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn list_dir(
    path: String,
    state: State<'_, WorkspaceState>,
) -> Result<Vec<DirEntry>, WorkspaceError> {
    let root = state.root()?;
    tauri::async_runtime::spawn_blocking(move || crate::workspace::files::list_dir(&root, &path))
        .await
        .map_err(io)?
}

#[tauri::command]
#[specta::specta]
pub async fn read_file(
    path: String,
    state: State<'_, WorkspaceState>,
) -> Result<FileContent, WorkspaceError> {
    let root = state.root()?;
    tauri::async_runtime::spawn_blocking(move || crate::workspace::files::read_file(&root, &path))
        .await
        .map_err(io)?
}

/// New file from the file tree: the user's own action, so no diff or approval.
#[tauri::command]
#[specta::specta]
pub async fn new_file(
    path: String,
    state: State<'_, WorkspaceState>,
) -> Result<String, WorkspaceError> {
    let root = state.root()?;
    tauri::async_runtime::spawn_blocking(move || crate::workspace::files::new_file(&root, &path))
        .await
        .map_err(io)?
}

#[tauri::command]
#[specta::specta]
pub async fn new_folder(
    path: String,
    state: State<'_, WorkspaceState>,
) -> Result<String, WorkspaceError> {
    let root = state.root()?;
    tauri::async_runtime::spawn_blocking(move || crate::workspace::files::new_folder(&root, &path))
        .await
        .map_err(io)?
}

/// Rename, or move by dragging in the tree; returns the new path.
#[tauri::command]
#[specta::specta]
pub async fn rename_entry(
    from: String,
    to: String,
    state: State<'_, WorkspaceState>,
) -> Result<String, WorkspaceError> {
    let root = state.root()?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::workspace::files::rename_entry(&root, &from, &to)
    })
    .await
    .map_err(io)?
}

/// Delete from the tree: to the Recycle Bin or Trash, after the UI asked.
#[tauri::command]
#[specta::specta]
pub async fn delete_entry(
    path: String,
    state: State<'_, WorkspaceState>,
) -> Result<(), WorkspaceError> {
    let root = state.root()?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::workspace::files::delete_entry(&root, &path, crate::workspace::files::to_trash)
    })
    .await
    .map_err(io)?
}

#[tauri::command]
#[specta::specta]
pub async fn write_file(
    req: WriteFile,
    state: State<'_, WorkspaceState>,
) -> Result<String, WorkspaceError> {
    let root = state.root()?;
    tauri::async_runtime::spawn_blocking(move || crate::workspace::files::write_file(&root, req))
        .await
        .map_err(io)?
}

/// The open folder's AGENTS.md or CLAUDE.md, and whether the user follows it.
#[tauri::command]
#[specta::specta]
pub async fn project_instructions(
    state: State<'_, WorkspaceState>,
    services: State<'_, Services>,
) -> Result<Option<ProjectInstructions>, WorkspaceError> {
    let root = state.root()?;
    // Blocking file work, off this runtime worker.
    tokio::task::block_in_place(|| instructions::project(&services, &root)).map_err(storage)
}

/// The user's yes or no to the text whose hash they were shown.
#[tauri::command]
#[specta::specta]
pub async fn follow_instructions(
    hash: String,
    follow: bool,
    state: State<'_, WorkspaceState>,
    services: State<'_, Services>,
) -> Result<(), WorkspaceError> {
    let root = state.root()?;
    tokio::task::block_in_place(|| instructions::follow(&services, &root, &hash, follow))
}
