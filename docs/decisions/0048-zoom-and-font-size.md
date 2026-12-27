# 0048 · Zoom and font size

Date: 2026-12-27 · Status: accepted (the human: "also add font size and zoom-in & zoom-out resizing, I tried to zoom in using Ctrl++ aswell as Ctrl+scroll wheel & two fingers gesture to zoom in / increase size nothing worked.")

## Context

The app had no way to make it bigger. Ctrl and +, Ctrl and the scroll wheel and a touchpad pinch did nothing.

Tried on Windows 11, WebView2, release build. Ctrl + wheel and Ctrl + = reach the page. A touchpad pinch **never reaches the page** unless Tauri's `zoomHotkeysEnabled` is on. With it on, the pinch arrives as `wheel` events with `ctrlKey` and small deltas, and `preventDefault` stops WebView2 from magnifying on its own.

## Options

1. **The webview's own zoom, set from Rust (`WebviewWindow::set_zoom`) (chosen).** It needs no new capability permission.
2. **CSS `zoom`.** Rejected: it breaks `100vh`, and the pointer positions that CodeMirror, xterm and the virtual lists work out.
3. **Tauri's zoom hotkeys alone.** Rejected: the zoom isn't saved and can't be shown in Settings, and on macOS and Linux it injects a script that zooms in 20% steps through a permission the app doesn't grant.

## Choice

- Two settings in **Settings → Size**, saved in SQLite. **Zoom** makes everything bigger or smaller: 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200 percent, as in Chromium. **Font size** changes text only: Small, Default, Large, Extra large (0.9, 1, 1.15, 1.3 times).
- The page handles every zoom gesture itself and calls `preventDefault`, so there is one zoom level: Ctrl (Cmd) and + or −, Ctrl + 0 for 100%, Ctrl and the wheel, a pinch.
- `zoomHotkeysEnabled` is on for Windows only, because the pinch needs it. So Tauri doesn't create the window itself (`"create": false`); `setup` builds it from the config and applies the saved zoom before the page shows.
- Font size goes through Tailwind's text variables, multiplied by `--type-scale`, so spacing stays.

## Consequences

- Ctrl+Shift+− is left alone: it is undo in a terminal.
- New small text uses `text-2xs` or `text-3xs`, not a fixed pixel size, or Font size won't change it.
- When the panels don't fit side by side, Workspace and Chat scroll sideways.
- **Checked:** every gesture in a release build on Windows 11 with a simulated pinch (DevTools protocol), then a pinch with real fingers by the human (2026-12-27).
- **Not checked:** any of this on macOS or Linux.
