use crate::attachments::{self, AttachmentStore, ChatInput};
use crate::connections::{AppError, Services};
use crate::gateway::ChatEvent;
use crate::instructions;
use crate::tools::approvals::Approvals;
use crate::workspace::WorkspaceState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use tauri::ipc::Channel;
use tauri::{Manager, State};
use tokio_util::sync::CancellationToken;

#[derive(
    Serialize, Deserialize, specta::Type, Clone, Copy, Debug, PartialEq, Eq, Hash,
)]
#[serde(rename_all = "camelCase")]
pub enum ChatSurface {
    Chat,
    Workspace,
}

impl ChatSurface {
    /// The folder whose instructions count: only the workspace has one, so Hyper
    /// Mode in Chat never gets a folder's (decision 0046).
    pub fn folder(self, workspace: &WorkspaceState) -> Option<std::path::PathBuf> {
        match self {
            Self::Workspace => workspace.root().ok(),
            Self::Chat => None,
        }
    }
}

#[derive(Default)]
pub struct ChatState {
    current: Mutex<HashMap<ChatSurface, CancellationToken>>,
}

impl ChatState {
    pub fn begin(&self, surface: ChatSurface) -> CancellationToken {
        let mut guard = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(prev) = guard.remove(&surface) {
            prev.cancel();
        }
        let token = CancellationToken::new();
        guard.insert(surface, token.clone());
        token
    }

    pub fn stop(&self, surface: ChatSurface) {
        let mut guard = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(token) = guard.remove(&surface) {
            token.cancel();
        }
    }
}

#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn send_message(
    chat: State<'_, ChatState>,
    services: State<'_, Services>,
    store: State<'_, AttachmentStore>,
    workspace: State<'_, WorkspaceState>,
    surface: ChatSurface,
    connection_id: u32,
    model_id: String,
    messages: Vec<ChatInput>,
    on_event: Channel<ChatEvent>,
) -> Result<(), AppError> {
    // Registered first, so a Stop pressed while attachments load cancels this reply.
    let cancel = chat.begin(surface);
    // Reads every attached file and encodes images: blocking work, moved off this
    // runtime worker. Tauri's runtime is multi-threaded, which block_in_place needs.
    let (mut messages, mut images) = tokio::task::block_in_place(|| {
        attachments::prepare(&services, &store, connection_id, &model_id, messages)
    })?;
    let folder = surface.folder(&workspace);
    let context = services.context_tokens(connection_id, &model_id);
    let extra = tokio::task::block_in_place(|| {
        instructions::for_prompt(&services, folder.as_deref(), context)
    });
    instructions::add_to(&mut messages, &mut images, extra);
    let result = services
        .stream(connection_id, model_id.clone(), messages, images, on_event.clone(), cancel)
        .await;

    match result {
        Ok(usage) => {
            if usage.effort_ignored {
                services.mark_effort_ignored(connection_id, &model_id);
            }
            let _ = on_event.send(ChatEvent::Done(usage));
            Ok(())
        }
        Err(AppError::Provider { error }) => {
            let _ = on_event.send(ChatEvent::Error(error));
            Ok(())
        }
        Err(cmd_err) => Err(cmd_err),
    }
}

#[tauri::command]
#[specta::specta]
pub fn stop_reply(state: State<'_, ChatState>, surface: ChatSurface) {
    state.stop(surface);
}

#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn run_agent(
    chat: State<'_, ChatState>,
    services: State<'_, Services>,
    // The rest of the app's state comes from here: a specta command takes at most 10 arguments.
    app: tauri::AppHandle,
    surface: ChatSurface,
    connection_id: u32,
    model_id: String,
    messages: Vec<ChatInput>,
    options: crate::tools::AgentOptions,
    on_event: Channel<ChatEvent>,
) -> Result<(), AppError> {
    let invalid = |message: &str| AppError::InvalidInput {
        message: message.to_string(),
    };
    let home = || {
        let dir = app.path().home_dir().ok();
        dir.and_then(|dir| std::fs::canonicalize(dir).ok())
            .ok_or_else(|| invalid("Couldn't find your home folder."))
    };
    let root = match surface {
        ChatSurface::Workspace => app
            .state::<WorkspaceState>()
            .root()
            .map_err(|_| invalid("Open a folder first."))?,
        // Chat has tools only in Hyper Mode, from the home folder (decision 0036).
        ChatSurface::Chat if options.hyper => home()?,
        ChatSurface::Chat => return Err(invalid("Turn on Hyper Mode first.")),
    };

    // Registered first, so a Stop pressed while attachments load cancels this run.
    let cancel = chat.begin(surface);
    let approvals = app.state::<Approvals>();
    let store = app.state::<AttachmentStore>();
    let hub = app.state::<crate::mcp::hub::Hub>();
    // Blocking file work, as in send_message.
    let (messages, images) = tokio::task::block_in_place(|| {
        attachments::prepare(&services, &store, connection_id, &model_id, messages)
    })?;
    let servers = services.mcp_servers()?;
    let provider = services.provider_for(connection_id)?;
    let local = services.model_options(connection_id, &model_id);
    let context = services.context_tokens(connection_id, &model_id);
    let vision = services.supports_vision(connection_id, &model_id) == Some(true);
    let text_limit = crate::tools::text_budget(context);
    let hyper = if options.hyper {
        Some(crate::tools::agent::Hyper {
            services: &services,
            home: home()?,
            history_limit: crate::tools::history_budget(context),
        })
    } else {
        None
    };
    let folder = crate::workspace::display_path(&root);
    let instructions_root = surface.folder(&app.state::<WorkspaceState>());
    let instructions = tokio::task::block_in_place(|| {
        instructions::for_prompt(&services, instructions_root.as_deref(), context)
    });
    // A storage error counts as not allowed: the command then asks.
    let command_allowed =
        |command: &str| services.is_command_allowed(&folder, command).unwrap_or(false);

    let result = crate::tools::agent::run_with_images(crate::tools::agent::AgentRun {
        provider: provider.as_ref(),
        model: model_id.clone(),
        messages,
        instructions,
        root,
        approvals: &approvals,
        out: on_event.clone(),
        cancel,
        command_timeout: if options.hyper {
            crate::tools::HYPER_COMMAND_TIMEOUT
        } else {
            crate::tools::COMMAND_TIMEOUT
        },
        local,
        text_limit,
        review_at_end: options.review_at_end,
        run_commands: options.run_commands,
        command_allowed: &command_allowed,
        servers: Some(&app.state::<crate::tools::servers::Servers>()),
        vision,
        mcp: Some(crate::tools::agent::McpAccess {
            hub: &hub,
            servers,
        }),
        hyper,
    }, images)
    .await;

    match result {
        Ok(usage) => {
            if usage.effort_ignored {
                services.mark_effort_ignored(connection_id, &model_id);
            }
            let _ = on_event.send(ChatEvent::Done(usage));
            Ok(())
        }
        Err(err) => {
            let _ = on_event.send(ChatEvent::Error(err));
            Ok(())
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn begin_on_one_surface_keeps_the_other() {
        let s = ChatState::default();
        let chat1 = s.begin(ChatSurface::Chat);
        let ws1 = s.begin(ChatSurface::Workspace);
        assert!(!chat1.is_cancelled());
        assert!(!ws1.is_cancelled());

        let chat2 = s.begin(ChatSurface::Chat);
        assert!(chat1.is_cancelled());
        assert!(!chat2.is_cancelled());
        assert!(!ws1.is_cancelled());

        s.stop(ChatSurface::Workspace);
        assert!(ws1.is_cancelled());
        assert!(!chat2.is_cancelled());
    }
}
