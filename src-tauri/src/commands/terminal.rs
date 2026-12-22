use crate::connections::{AppError, Services};
use crate::harness::{self, Harness};
use crate::ollama::process;
use crate::tools::pty::{default_shell, Terminal, TerminalEvent, TerminalState};
use crate::workspace::{WorkspaceError, WorkspaceState};
use tauri::ipc::Channel;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn terminal_open(
    workspace: State<'_, WorkspaceState>,
    terminal: State<'_, TerminalState>,
    id: u32,
    cols: u16,
    rows: u16,
    on_event: Channel<TerminalEvent>,
) -> Result<(), WorkspaceError> {
    let root = workspace.root()?;
    let shell = default_shell();
    let term = Terminal::start(&root, shell, cols, rows, on_event)?;
    terminal.insert(id, term)
}

#[tauri::command]
#[specta::specta]
pub async fn terminal_write(
    terminal: State<'_, TerminalState>,
    id: u32,
    data: String,
) -> Result<(), WorkspaceError> {
    terminal.write(id, &data)
}

#[tauri::command]
#[specta::specta]
pub async fn terminal_resize(
    terminal: State<'_, TerminalState>,
    id: u32,
    cols: u16,
    rows: u16,
) -> Result<(), WorkspaceError> {
    terminal.resize(id, cols, rows)
}

#[tauri::command]
#[specta::specta]
pub async fn terminal_close(
    terminal: State<'_, TerminalState>,
    id: u32,
) -> Result<(), WorkspaceError> {
    terminal.close(id)
}

/// The coding agents found on this computer (decision 0042).
#[tauri::command]
#[specta::specta]
pub async fn installed_harnesses() -> Vec<Harness> {
    harness::installed()
}

/// Starts `harness` on the local model `model` in terminal `id`, in the open folder.
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn harness_open(
    services: State<'_, Services>,
    workspace: State<'_, WorkspaceState>,
    terminal: State<'_, TerminalState>,
    id: u32,
    harness: Harness,
    model: String,
    cols: u16,
    rows: u16,
    on_event: Channel<TerminalEvent>,
) -> Result<(), AppError> {
    if id == 0 {
        return Err(AppError::InvalidInput {
            message: "Terminal 0 is the shell.".to_string(),
        });
    }
    let root = workspace.root().map_err(|_| AppError::InvalidInput {
        message: "Open a folder first.".to_string(),
    })?;
    crate::ollama::service::ensure_running(&services).await?;
    let model = services.prepare_harness_model(&model).await?;
    let ollama = process::find_binary().ok_or_else(|| AppError::Ollama {
        message: "Ollama isn't installed.".to_string(),
    })?;
    let command = harness::command(&ollama, harness, &model);
    Terminal::start(&root, command, cols, rows, on_event)
        .and_then(|term| terminal.insert(id, term))
        .map_err(|e| AppError::Ollama {
            message: match e {
                WorkspaceError::Io { message } | WorkspaceError::Storage { message } => message,
                e => format!("{e:?}"),
            },
        })
}


/// The servers the agent started (decision 0030), for the terminal tabs.
#[tauri::command]
#[specta::specta]
pub fn server_list(
    servers: State<'_, crate::tools::servers::Servers>,
) -> Vec<crate::tools::servers::ServerInfo> {
    servers.list()
}

/// Shows a server in a tab: its kept output, then what it prints next.
#[tauri::command]
#[specta::specta]
pub fn server_attach(
    servers: State<'_, crate::tools::servers::Servers>,
    id: u32,
    on_event: Channel<TerminalEvent>,
) -> bool {
    servers.attach(id, on_event)
}

/// Stops a server and closes its tab.
#[tauri::command]
#[specta::specta]
pub fn server_stop(servers: State<'_, crate::tools::servers::Servers>, id: u32) -> bool {
    servers.stop(id)
}
