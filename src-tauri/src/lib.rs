pub mod attachments;
pub mod close_guard;
pub mod commands;
pub mod connections;
pub mod db;
pub mod gateway;
pub mod harness;
pub mod history;
pub mod instructions;
pub mod local_apps;
pub mod login_path;
pub mod mcp;
pub mod ollama;
pub mod relay;
pub mod secrets;
pub mod tools;
pub mod updates;
pub mod workspace;

use std::sync::Arc;
use std::time::Duration;
use tauri::Manager;
use tauri_specta::{collect_commands, Builder};

pub fn is_app_url(url: &tauri::Url) -> bool {
    if url.scheme() == "tauri" {
        return true;
    }
    if (url.scheme() == "http" || url.scheme() == "https")
        && url.host_str() == Some("tauri.localhost")
    {
        return true;
    }
    #[cfg(debug_assertions)]
    if url.scheme() == "http"
        && url.host_str() == Some("localhost")
        && url.port() == Some(1420)
    {
        return true;
    }
    false
}

fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![
        commands::connections::list_connections,
        commands::connections::add_connection,
        commands::connections::test_connection,
        commands::connections::available_models,
        commands::connections::replace_key,
        commands::connections::delete_connection,
        commands::connections::set_models,
        commands::connections::chat_models,
        commands::connections::set_default_model,
        commands::connections::set_model_vision,
        commands::connections::set_model_effort,
        commands::connections::detect_local_servers,
        commands::connections::stopped_local_apps,
        commands::connections::start_local_app,
        commands::chat::send_message,
        commands::chat::stop_reply,
        commands::workspace::open_folder,
        commands::workspace::recent_folders,
        commands::workspace::open_recent,
        commands::workspace::close_folder,
        commands::workspace::list_dir,
        commands::workspace::read_file,
        commands::workspace::write_file,
        commands::workspace::new_file,
        commands::workspace::new_folder,
        commands::workspace::rename_entry,
        commands::workspace::delete_entry,
        commands::workspace::project_instructions,
        commands::workspace::follow_instructions,
        commands::chat::run_agent,
        commands::tools::answer_tool,
        commands::tools::allow_command,
        commands::tools::list_allowed_commands,
        commands::tools::remove_allowed_command,
        commands::terminal::terminal_open,
        commands::terminal::terminal_write,
        commands::terminal::terminal_resize,
        commands::terminal::terminal_close,
        commands::terminal::installed_harnesses,
        commands::terminal::list_custom_harnesses,
        commands::terminal::add_custom_harness,
        commands::terminal::remove_custom_harness,
        commands::terminal::harness_open,
        commands::terminal::harness_continue,
        commands::terminal::server_list,
        commands::terminal::server_attach,
        commands::terminal::server_stop,
        commands::history::list_conversations,
        commands::history::create_conversation,
        commands::history::delete_conversation,
        commands::history::delete_messages_from,
        commands::history::export_chat,
        commands::attachments::watch_drops,
        commands::attachments::pick_attachments,
        commands::attachments::attach_bytes,
        commands::attachments::read_attachment,
        commands::attachments::discard_attachment,
        commands::history::set_conversation_pinned,
        commands::history::set_conversation_archived,
        commands::history::load_messages,
        commands::history::append_message,
        commands::ollama::ollama_status,
        commands::ollama::ollama_start,
        commands::ollama::ollama_open_download,
        commands::ollama::ollama_models,
        commands::ollama::ollama_pull,
        commands::ollama::ollama_cancel_pull,
        commands::ollama::ollama_delete,
        commands::ollama::ollama_unload,
        commands::ollama::set_model_context,
        commands::settings::get_settings,
        commands::settings::set_theme,
        commands::settings::set_keep_alive,
        commands::settings::set_text_size,
        commands::settings::set_zoom,
        commands::settings::set_check_updates,
        commands::settings::set_custom_instructions,
        commands::mcp::list_mcp_servers,
        commands::mcp::add_mcp_server,
        commands::mcp::set_mcp_server_enabled,
        commands::mcp::set_mcp_server_auto_approve,
        commands::mcp::delete_mcp_server,
        commands::mcp::test_mcp_server,
        commands::mcp::cancel_mcp_test,
        commands::mcp::sign_in_mcp_server,
        commands::mcp::set_mcp_server_token,
        commands::mcp::sign_out_mcp_server,
        commands::updates::app_version,
        commands::updates::check_update,
        commands::updates::install_update,
        close_guard::set_unsaved,
        close_guard::watch_close,
        close_guard::quit_app,
    ])
}

pub fn run() -> tauri::Result<()> {
    let builder = specta_builder();
    let app = close_guard::with_quit_menu(tauri::Builder::default())
        .plugin(tauri_plugin_dialog::init())
        // Driven only from Rust (commands/updates.rs); no updater permission is
        // granted, so the window cannot call the plugin's own commands.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("nav-guard")
                .on_navigation(|_window, url| is_app_url(url))
                .build(),
        )
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&app_data_dir)?;
            let db_path = app_data_dir.join("aidp.db");
            let db = db::open(&db_path)?;
            let http = gateway::http::client()?;
            let online_http = http.clone();
            app.manage(connections::Services::new(
                db,
                Arc::new(secrets::Keychain),
                http,
            ));
            app.manage(attachments::AttachmentStore::new(
                app_data_dir.join("attachments"),
            ));
            // Files no message refers to (taken out of a composer, left in one at
            // quit, or from a chat deleted within the hour) go an hour after their
            // last use: a composer in another window of the app may still hold one.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let _ = attachments::remove_unused(
                    &handle.state::<connections::Services>(),
                    &handle.state::<attachments::AttachmentStore>(),
                    attachments::UNUSED_GRACE,
                );
            });
            let hub = mcp::hub::Hub::new(app_data_dir.join("mcp"))
                .with_online(online_http, Arc::new(secrets::Keychain));
            app.manage(hub.clone());
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    hub.stop_idle(mcp::IDLE_STOP).await;
                }
            });
            // Built here, after the state it uses, not by Tauri ("create": false),
            // for the zoom hotkeys. Without them WebView2 keeps a touchpad pinch to
            // itself. Windows only: elsewhere Tauri adds a script that zooms by itself.
            let config = app
                .config()
                .app
                .windows
                .first()
                .ok_or("tauri.conf.json has no window")?;
            let window = tauri::WebviewWindowBuilder::from_config(app, config)?
                .zoom_hotkeys_enabled(cfg!(windows))
                .build()?;
            // Zoomed before the page shows. A failure here leaves it at 100%.
            if let Ok(settings) = app.state::<connections::Services>().get_settings() {
                let _ = window.set_zoom(f64::from(settings.zoom) / 100.0);
            }
            Ok(())
        })
        .manage(commands::attachments::DropWatch::default())
        .manage(commands::chat::ChatState::default())
        .manage(workspace::WorkspaceState::default())
        .manage(tools::approvals::Approvals::default())
        .manage(tools::pty::TerminalState::default())
        .manage(tools::servers::Servers::default())
        .manage(commands::ollama::OllamaState::default())
        .manage(close_guard::CloseGuard::default())
        .manage(updates::UpdateState::default())
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                let guard = window.state::<close_guard::CloseGuard>();
                if guard.should_block() {
                    api.prevent_close();
                    guard.notify_close_requested();
                }
            }
            // Dropped files are read here, so no path ever comes from the UI.
            tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                let app = window.app_handle().clone();
                let paths = paths.clone();
                tauri::async_runtime::spawn(async move {
                    let store = app.state::<attachments::AttachmentStore>();
                    let dropped = attachments::add_paths(&store, paths).await;
                    app.state::<commands::attachments::DropWatch>().send(dropped);
                });
            }
            _ => {}
        })
        .invoke_handler(builder.invoke_handler())
        .build(tauri::generate_context!())?;
    app.run(|handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            tauri::async_runtime::block_on(handle.state::<mcp::hub::Hub>().stop_all());
            handle.state::<tools::servers::Servers>().stop_all();
            #[cfg(not(windows))]
            tools::command::end_running();
        }
    });
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use specta_typescript::Typescript;

    #[test]
    fn nav_guard_allows_only_app_urls() {
        let ok = |u: &str| is_app_url(&tauri::Url::parse(u).unwrap());
        assert!(ok("tauri://localhost/"));
        assert!(ok("http://tauri.localhost/index.html"));
        assert!(!ok("https://example.com/"));
        assert!(!ok("http://localhost:8080/"));
        #[cfg(debug_assertions)]
        assert!(ok("http://localhost:1420/"));
    }

    #[test]
    fn export_bindings() {
        specta_builder()
            .export(Typescript::default(), "../src/lib/bindings.ts")
            .expect("failed to export TypeScript bindings");
    }
}
