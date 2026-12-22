use crate::connections::{AppError, Services};
use crate::harness::{self, CustomHarness, Harness};
use crate::ollama::process;
use crate::relay::Lease;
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

/// The coding agents found on this computer (decision 0042), then the user's own.
#[tauri::command]
#[specta::specta]
pub async fn installed_harnesses(
    services: State<'_, Services>,
) -> Result<Vec<Harness>, AppError> {
    let mut list = harness::installed();
    let saved = services.custom_harnesses()?;
    list.extend(saved.into_iter().map(|h| Harness::Custom(h.name)));
    Ok(list)
}

#[tauri::command]
#[specta::specta]
pub fn list_custom_harnesses(
    services: State<'_, Services>,
) -> Result<Vec<CustomHarness>, AppError> {
    services.custom_harnesses()
}

#[tauri::command]
#[specta::specta]
pub fn add_custom_harness(
    services: State<'_, Services>,
    name: String,
    command: String,
) -> Result<(), AppError> {
    services.add_custom_harness(&name, &command)
}

#[tauri::command]
#[specta::specta]
pub fn remove_custom_harness(
    services: State<'_, Services>,
    name: String,
) -> Result<(), AppError> {
    services.remove_custom_harness(&name)
}

/// Starts `harness` on `model` in terminal `id`, in the open folder: an Ollama model,
/// or with `connection_id` that connection's model through the relay (decision 0045).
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
    connection_id: Option<u32>,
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
    // The user's own command comes from what is saved: the UI only names it.
    let own = match &harness {
        Harness::Custom(name) => Some(
            services
                .custom_harnesses()?
                .into_iter()
                .find(|h| h.name == *name)
                .ok_or_else(|| AppError::InvalidInput {
                    message: format!("{name} isn't in Settings anymore."),
                })?,
        ),
        _ => None,
    };
    if let Some(connection_id) = connection_id {
        let usage = on_event.clone();
        let (command, lease) = harness::cloud(
            &services,
            &terminal.relay,
            id,
            &harness,
            own.as_ref().map(|h| h.command.as_str()),
            connection_id,
            &model,
            move |used| {
                let _ = usage.send(TerminalEvent::Usage(used.into()));
            },
        )
        .await?;
        return start(&terminal, id, &root, command, cols, rows, on_event, Some(lease));
    }
    crate::ollama::service::ensure_running(&services).await?;
    let model = services.prepare_harness_model(&model).await?;
    let command = match own {
        Some(own) => harness::custom_command(&own.command, &model),
        None => {
            let ollama = process::find_binary().ok_or_else(|| AppError::Ollama {
                message: "Ollama isn't installed.".to_string(),
            })?;
            harness::command(&ollama, harness, &model)
        }
    };
    start(&terminal, id, &root, command, cols, rows, on_event, None)
}

/// Starts a harness's terminal. The lease, if any, lives as long as the terminal,
/// and ends here if the start fails.
#[allow(clippy::too_many_arguments)]
fn start(
    terminal: &TerminalState,
    id: u32,
    root: &std::path::Path,
    command: portable_pty::CommandBuilder,
    cols: u16,
    rows: u16,
    on_event: Channel<TerminalEvent>,
    lease: Option<Lease>,
) -> Result<(), AppError> {
    Terminal::start(root, command, cols, rows, on_event)
        .and_then(|term| {
            let term = term.ending_children();
            let term = match lease {
                Some(lease) => term.holding(Box::new(lease)),
                None => term,
            };
            terminal.insert(id, term)
        })
        .map_err(|e| AppError::Ollama {
            message: match e {
                WorkspaceError::Io { message } | WorkspaceError::Storage { message } => message,
                e => format!("{e:?}"),
            },
        })
}

/// Continue: a paused cloud tab may use another batch of tokens.
#[tauri::command]
#[specta::specta]
pub fn harness_continue(terminal: State<'_, TerminalState>, id: u32) {
    terminal.relay.resume(id);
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
