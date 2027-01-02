/**
 * Text fields keep the webview's own menu (Cut, Copy, Paste), which has no
 * Refresh. The terminal counts: its menu is that of the text area inside it.
 */
const TEXT_FIELD =
  'input:not([type="checkbox"], [type="radio"]), textarea, [contenteditable]:not([contenteditable="false"]), .xterm';

/**
 * Stops the webview reloading the page, which would drop unsaved files and a
 * running agent's cards: F5, Ctrl+R and the right-click menu's Refresh. The
 * events travel on, so a terminal still gets its keys and the app's own menus
 * still open. Returns its clean-up.
 */
export function blockReload(): () => void {
  const onKey = (e: KeyboardEvent) => {
    // keyCode too: on a Russian layout the same key types another letter.
    // Not with Alt: AltGr types characters.
    const r = e.key.toLowerCase() === "r" || e.keyCode === 82;
    if (e.key === "F5" || (r && (e.ctrlKey || e.metaKey) && !e.altKey)) e.preventDefault();
  };
  const onMenu = (e: MouseEvent) => {
    if (!(e.target as Element).closest?.(TEXT_FIELD)) e.preventDefault();
  };

  const listening = new AbortController();
  const options = { capture: true, signal: listening.signal };
  window.addEventListener("keydown", onKey, options);
  window.addEventListener("contextmenu", onMenu, options);
  return () => listening.abort();
}
