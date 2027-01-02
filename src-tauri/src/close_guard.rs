use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::ipc::Channel;

#[derive(Default)]
pub struct CloseGuard {
    unsaved: AtomicBool,
    channel: Mutex<Option<Channel<bool>>>,
}

impl CloseGuard {
    pub fn set_unsaved(&self, unsaved: bool) {
        self.unsaved.store(unsaved, Ordering::SeqCst);
    }

    pub fn has_unsaved(&self) -> bool {
        self.unsaved.load(Ordering::SeqCst)
    }

    pub fn watch(&self, channel: Channel<bool>) {
        let mut guard = self.channel.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(channel);
    }

    // Without a listening window nobody can answer the prompt, so never trap the user.
    pub fn should_block(&self) -> bool {
        self.unsaved.load(Ordering::SeqCst)
            && self
                .channel
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
    }

    pub fn notify_close_requested(&self) {
        let guard = self.channel.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ch) = guard.as_ref() {
            let _ = ch.send(true);
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn set_unsaved(state: tauri::State<'_, CloseGuard>, unsaved: bool) {
    state.set_unsaved(unsaved);
}

#[tauri::command]
#[specta::specta]
pub fn watch_close(state: tauri::State<'_, CloseGuard>, on_close: Channel<bool>) {
    state.watch(on_close);
}

#[tauri::command]
#[specta::specta]
pub fn quit_app(app: tauri::AppHandle, state: tauri::State<'_, CloseGuard>) {
    state.set_unsaved(false);
    app.exit(0);
}

/// macOS: Tauri's default menu, whose Quit (Cmd+Q) ends the app without asking anyone,
/// so the unsaved-files question never came. Ours closes the window, as its button does.
#[cfg(target_os = "macos")]
pub fn with_quit_menu(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    use tauri::Manager;
    builder.menu(quit_menu).on_menu_event(|app, event| {
        if event.id() != "quit" {
            return;
        }
        match app.get_webview_window("main") {
            Some(window) => {
                // The question must be where the user can see it.
                let _ = window.unminimize();
                let _ = window.set_focus();
                let _ = window.close();
            }
            None => app.exit(0),
        }
    })
}

#[cfg(not(target_os = "macos"))]
pub fn with_quit_menu(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
}

#[cfg(target_os = "macos")]
fn quit_menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let menu = Menu::default(app)?;
    // The first submenu is the app's own, and Quit is its last item.
    if let Some(own) = menu.items()?.first().and_then(|item| item.as_submenu()) {
        if let Some(last) = own.items()?.len().checked_sub(1) {
            own.remove_at(last)?;
        }
        let text = format!("Quit {}", app.package_info().name);
        own.append(&MenuItem::with_id(app, "quit", text, true, Some("Cmd+Q"))?)?;
    }
    Ok(menu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_guard_blocks_only_when_unsaved() {
        let guard = CloseGuard::default();
        guard.watch(Channel::new(|_| Ok(())));
        assert!(!guard.should_block());
        guard.set_unsaved(true);
        assert!(guard.should_block());
        guard.set_unsaved(false);
        assert!(!guard.should_block());
    }

    #[test]
    fn close_guard_never_blocks_without_a_listening_window() {
        let guard = CloseGuard::default();
        guard.set_unsaved(true);
        assert!(!guard.should_block());
    }
}

