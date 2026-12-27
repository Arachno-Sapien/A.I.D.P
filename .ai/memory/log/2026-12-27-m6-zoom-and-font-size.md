# 2026-12-27 · M6 · zoom and font size
Agent: Claude Code (Opus 5.6 planned and reviewed, Sonnet built and wrote the docs)
Task: the human's "also add font size and zoom-in & zoom-out resizing" (Ctrl +, Ctrl + wheel and pinch did nothing)
Changed: src/features/settings/ (size.ts, store, SettingsScreen), src/App.css, terminal, src-tauri (two settings, window built in setup), tests, docs
Decisions: webview zoom set from Rust, not CSS zoom; zoomHotkeysEnabled on Windows only, for the pinch (docs/decisions/0048)
Problems: WebView2 never passes a touchpad pinch to the page unless zoomHotkeysEnabled is on
Also fixed: Workspace and Chat scroll sideways when panels don't fit; no-model cards no longer push the message box out
Live check (release build, own identifier, Windows 11): all 17 gesture steps pass (Ctrl and + − 0, numpad, wheel, simulated pinch, both ends); opens at the saved zoom; Send can be reached in Chat and Workspace at 100% and 200%, Default and Extra large; a click in zoomed code lands on the right letter; unsaved work still holds the close back; Tab indents
Memory at idle: 129 MB at 100%, 140 MB at 150% (Task Manager)
Limit: Extra large at 200% in a 1024×640 window leaves almost no room for the messages; fine in a bigger window
Tests: gate green on Windows: 536 Rust, 603 Vitest, clippy and typecheck clean
Quit problem: the human wondered if having the released app open caused it; it wasn't running then (known-issues.md)
Pinch with real fingers: works, tried by the human in `npm run tauri dev` on Windows
Not checked: macOS and Linux
Next: rc.22, on the human's "Yes, release rc.22"
