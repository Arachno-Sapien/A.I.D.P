# M6 · Zoom and font size

The human, 2026-12-27: "also add font size and zoom-in & zoom-out resizing, I tried to zoom in using Ctrl++ aswell as Ctrl+scroll wheel & two fingers gesture to zoom in / increase size nothing worked."

Two settings, both kept between starts:

- **Zoom** makes everything bigger or smaller, as in a browser: Ctrl (Cmd) and + or −, Ctrl and the scroll wheel, a two-finger pinch on a touchpad, Ctrl and 0 for 100%, and buttons in Settings.
- **Font size** changes text only (chat, editor, terminal, the rest of the interface): Small, Default, Large, Extra large, in Settings.

## What was checked first (Windows 11, WebView2, release build)

| Tauri's `zoomHotkeysEnabled` | Ctrl + wheel | Ctrl + = | Touchpad pinch |
| --- | --- | --- | --- |
| off (today) | reaches the page | reaches the page | **never reaches the page** |
| on | reaches the page | reaches the page | reaches the page as `wheel` events with `ctrlKey`, small deltas; `preventDefault` stops WebView2's own magnifying |

A 2× pinch adds up to a `deltaY` of about −69 (100 × ln 2); one wheel notch is ±100. The pinch was a simulated one (DevTools protocol), not fingers on a touchpad.

## Decided

1. **The webview's own zoom, set from Rust** (`WebviewWindow::set_zoom`), not CSS `zoom`: CSS zoom breaks `100vh` and the pointer positions CodeMirror, xterm and the virtual lists work out. From Rust, no new capability permission is needed.
2. **`zoomHotkeysEnabled` on for Windows only**, because the pinch needs it. On macOS and Linux it injects a script that zooms by itself in 20% steps through a permission the app doesn't grant. The window is therefore built in `setup` from the config (`"create": false`) with `.zoom_hotkeys_enabled(cfg!(windows))`.
3. **The page handles every zoom gesture itself** and calls `preventDefault`, so there is one zoom level, saved and shown in Settings.
4. **Steps as in Chromium:** 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200.
5. **Font size through Tailwind's text variables**, so spacing stays.

## Task 1: Rust

- `src-tauri/src/connections.rs`: `AppSettings` gets `text_size: TextSize` (enum `small`, `medium` (default), `large`, `extraLarge`, written like `KeepAlive`: `as_str`, `from_str_opt`) and `zoom: u16` (percent). Keys `text_size` and `zoom`. `set_text_size`, `set_zoom`; `set_zoom` refuses anything outside 50 to 200 with `InvalidInput`. A stored zoom that is missing, not a number or out of range reads as 100.
- `src-tauri/src/commands/settings.rs`: `set_text_size`, and `set_zoom(window: tauri::WebviewWindow, services, percent: u16)`: save (which checks), then `window.set_zoom(f64::from(percent) / 100.0)`. Register both in `lib.rs`.
- `src-tauri/tauri.conf.json`: `"create": false` on the window. `lib.rs`: at the **end** of `setup`, after every `app.manage`, build it from `app.config().app.windows` with `WebviewWindowBuilder::from_config`, `.zoom_hotkeys_enabled(cfg!(windows))`, `.build()?`, then apply the saved zoom, so it doesn't start at 100% and jump. A zoom that can't be read or set must not stop the app from starting.
- Tests: extend `settings_round_trip` in `src-tauri/tests/connections.rs`; one new test for 49, 201 and a stored value that isn't a zoom.
- `cargo test` regenerates `src/lib/bindings.ts`. Never edit it by hand.

## Task 2: interface

- New `src/features/settings/size.ts` (one file for both):
  - `TEXT_SCALE`: small 0.9, medium 1, large 1.15, extraLarge 1.3. `applyTextSize(size)` sets `--type-scale` on the root element.
  - `ZOOM_LEVELS`, `stepZoom(current, 1 | -1)`: the next level up or down, also from a value between two levels; stays at the ends.
  - `watchZoom()`: listeners on `window`, capture phase, returns its clean-up. Called once from `App.tsx`.
    - **Keys:** Ctrl or Cmd, without Alt. In: `+` or `=`. Out: `-` only, because Ctrl+Shift+− is undo in a terminal and must still reach it. 100%: `0`, also by `code` (`Digit0`, `Numpad0`), since some layouts need Shift for a digit. `preventDefault` and `stopPropagation`, so the terminal doesn't get the key too.
    - **Wheel:** only with `ctrlKey`; listener `{ passive: false, capture: true }`; always `preventDefault`, and `stopPropagation` so nothing scrolls. Add up `deltaY`; at 20 or more in one direction take one step and start again from 0; start again when the direction changes. One wheel notch is one step, a 2× pinch is three.
    - **macOS pinch:** WebKit sends `gesturestart` and `gesturechange` with `scale` instead. Turn the change since the last event into `-100 * ln(ratio)` and add it up the same way. `preventDefault` on both.
    - Nothing before the settings are loaded, or the first step would start from the wrong zoom.
- `src/features/settings/store.ts`: `textSize`, `zoom`, `setTextSize`, `setZoom`, in the pattern of the setters there: shown at once, put back with the reason if saving fails. For zoom put the old value back only if no later step has changed it.
- `src/App.css`: `:root { --type-scale: 1; }` outside `@theme`, not under `--text-*`, where Tailwind would make a size of it. In `@theme`: `--text-xs`, `--text-sm`, `--text-base`, `--text-lg`, `--text-xl` as `calc(<Tailwind's value> * var(--type-scale))`; Tailwind's line heights are ratios and stay. Add `--text-2xs` (0.6875rem) and `--text-3xs` (0.625rem) the same way, and replace every `text-[11px]` and `text-[10px]` in `src/` with them.
- `src/features/workspace/diagnostics/index.ts`: the `11px` becomes `var(--text-2xs)`.
- Terminal (`term.ts`, `TerminalPanel.tsx`): font size 12 × scale at mount, and `setFontSize` with a new fit when it changes, next to `setTheme`.
- `SettingsScreen.tsx`, a section **Size** right after Theme, looking like the others:
  - Font size: four buttons in a `role="group"` with `aria-pressed`, like Theme.
  - Zoom: **−** (`Zoom out`), the percentage in an `<output>`, **+** (`Zoom in`), **Reset**. − and + are off at the ends.
  - One line of help: Ctrl (Cmd on a Mac) and + or −, Ctrl and the scroll wheel, or a two-finger pinch; Ctrl and 0 for 100%.
- Tests first: `size.test.ts` (steps, ends, a value between levels, one notch, small pinch deltas adding up, change of direction, a plain scroll left alone, Ctrl+Shift+− left alone, Ctrl+0, nothing before loading), store tests, Settings screen tests, terminal font size.

## Task 3: review and live check (Opus)

Real app, own identifier, window titled as a test copy: every gesture, a restart at another zoom, all four screens at 50%, 150% and 200% and at Extra large, the editor's cursor and the terminal's size after a change, idle memory.

## Task 4: docs

Decision record 0048, `CHANGELOG.md`, user guide (settings and shortcuts), `docs/design.md` (Settings line), session log, `progress.md`. The website waits for the release.
