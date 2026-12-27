/** The two size settings: the text's own scale, and the zoom of the whole window. */
import type { TextSize } from "../../lib/bindings";
import { useSettingsStore } from "./store";

export const TEXT_SCALE: Record<TextSize, number> = {
  small: 0.9,
  medium: 1,
  large: 1.15,
  extraLarge: 1.3,
};

/** The text sizes in App.css are multiplied by --type-scale. */
export function applyTextSize(size: TextSize) {
  document.documentElement.style.setProperty("--type-scale", String(TEXT_SCALE[size]));
}

/** Chromium's zoom steps, between the limits Rust accepts. */
export const ZOOM_LEVELS = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

/** The next level up or down; the same value at the ends. */
export function stepZoom(current: number, direction: 1 | -1): number {
  const next =
    direction > 0
      ? ZOOM_LEVELS.find((level) => level > current)
      : [...ZOOM_LEVELS].reverse().find((level) => level < current);
  return next ?? current;
}

/** Wheel movement that makes one step: one notch is ±100, a 2× pinch about 69 in small parts. */
const WHEEL_STEP = 20;

/**
 * Takes over every zoom gesture, so there is one zoom level, saved and shown
 * in Settings. Returns its clean-up.
 */
export function watchZoom(): () => void {
  let moved = 0;
  let pinch = 1;

  // Not before the settings are loaded: the step would start from the wrong zoom.
  const zoomTo = (next: (current: number) => number) => {
    const { loaded, zoom, setZoom } = useSettingsStore.getState();
    if (!loaded) return;
    const value = next(zoom);
    if (value !== zoom) void setZoom(value);
  };

  /** Positive is zoom out, as deltaY is. */
  const move = (delta: number) => {
    if (delta * moved < 0) moved = 0;
    moved += delta;
    if (Math.abs(moved) < WHEEL_STEP) return;
    const direction = moved > 0 ? -1 : 1;
    // The rest is kept, so a pinch and the same one back take as many steps.
    moved %= WHEEL_STEP;
    zoomTo((current) => stepZoom(current, direction));
  };

  const onKey = (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    let next: (current: number) => number;
    if (e.key === "+" || e.key === "=") next = (current) => stepZoom(current, 1);
    // Not "_": Ctrl+Shift+- is undo in a terminal.
    else if (e.key === "-") next = (current) => stepZoom(current, -1);
    // By code too: some layouts need Shift for a digit.
    else if (e.key === "0" || e.code === "Digit0" || e.code === "Numpad0") next = () => 100;
    else return;
    e.preventDefault();
    e.stopPropagation();
    zoomTo(next);
  };

  // A touchpad pinch arrives as a wheel event with ctrlKey too.
  const onWheel = (e: WheelEvent) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    e.stopPropagation();
    // The webview divides the movement by the page's zoom; undone, or zooming
    // back would take fewer steps than zooming in did.
    move((e.deltaY * useSettingsStore.getState().zoom) / 100);
  };

  // A pinch on macOS: WebKit sends these, with the size since the pinch began.
  const onGesture = (e: Event) => {
    e.preventDefault();
    const { scale } = e as Event & { scale: number };
    if (e.type === "gesturechange") move(-100 * Math.log(scale / pinch));
    pinch = scale;
  };

  const listening = new AbortController();
  const options = { capture: true, passive: false, signal: listening.signal };
  window.addEventListener("keydown", onKey, options);
  window.addEventListener("wheel", onWheel, options);
  window.addEventListener("gesturestart", onGesture, options);
  window.addEventListener("gesturechange", onGesture, options);
  return () => listening.abort();
}
