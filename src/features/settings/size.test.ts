// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    setZoom: vi.fn().mockResolvedValue({ status: "ok", data: null }),
  },
}));

import { commands } from "../../lib/bindings";
import { applyTextSize, stepZoom, watchZoom } from "./size";
import { useSettingsStore } from "./store";

const zoom = () => useSettingsStore.getState().zoom;

/** Where the events come from, to see whether they got through. */
const target = document.body;

function key(init: KeyboardEventInit) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(event);
  return event;
}

function wheel(deltaY: number, ctrlKey = true) {
  const event = new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY, ctrlKey });
  target.dispatchEvent(event);
  return event;
}

/** As the webview sends a pinch: the movement divided by the page's zoom. */
function pinch(delta: number) {
  return wheel(delta / (zoom() / 100));
}

function gesture(type: string, scale: number) {
  const event = Object.assign(new Event(type, { bubbles: true, cancelable: true }), { scale });
  target.dispatchEvent(event);
  return event;
}

describe("text size", () => {
  it("sets the scale the text sizes are worked out from", () => {
    const scale = () => document.documentElement.style.getPropertyValue("--type-scale");
    applyTextSize("small");
    expect(scale()).toBe("0.9");
    applyTextSize("extraLarge");
    expect(scale()).toBe("1.3");
    applyTextSize("medium");
    expect(scale()).toBe("1");
  });
});

describe("zoom steps", () => {
  it("goes to the next level and stays at the ends", () => {
    expect(stepZoom(100, 1)).toBe(110);
    expect(stepZoom(100, -1)).toBe(90);
    expect(stepZoom(200, 1)).toBe(200);
    expect(stepZoom(50, -1)).toBe(50);
  });

  it("finds the next level from a value between two", () => {
    expect(stepZoom(105, 1)).toBe(110);
    expect(stepZoom(105, -1)).toBe(100);
  });
});

describe("zoom gestures", () => {
  let stop: () => void;

  beforeEach(() => {
    vi.clearAllMocks();
    useSettingsStore.setState({ zoom: 100, loaded: true });
    stop = watchZoom();
  });

  afterEach(() => stop());

  it("zooms with Ctrl or Cmd and + or -, and keeps the key from the page", () => {
    const reached = vi.fn();
    target.addEventListener("keydown", reached);
    expect(key({ key: "=", ctrlKey: true }).defaultPrevented).toBe(true);
    expect(zoom()).toBe(110);
    key({ key: "+", ctrlKey: true, shiftKey: true });
    expect(zoom()).toBe(125);
    key({ key: "-", metaKey: true });
    expect(zoom()).toBe(110);
    expect(commands.setZoom).toHaveBeenLastCalledWith(110);
    expect(reached).not.toHaveBeenCalled();
    target.removeEventListener("keydown", reached);
  });

  it("goes back to 100% with Ctrl+0, also where a digit needs Shift", () => {
    for (const init of [{ key: "0" }, { key: "à", code: "Digit0" }, { key: "Insert", code: "Numpad0" }]) {
      useSettingsStore.setState({ zoom: 150 });
      key({ ...init, ctrlKey: true });
      expect(zoom()).toBe(100);
    }
  });

  it("leaves other keys alone, Ctrl+Shift+- among them", () => {
    for (const init of [
      { key: "_", code: "Minus", ctrlKey: true, shiftKey: true },
      { key: "-" },
      { key: "-", ctrlKey: true, altKey: true },
      { key: "s", ctrlKey: true },
    ]) {
      expect(key(init).defaultPrevented).toBe(false);
    }
    expect(zoom()).toBe(100);
  });

  it("takes one step for one notch of the wheel", () => {
    expect(wheel(-100).defaultPrevented).toBe(true);
    expect(zoom()).toBe(110);
    wheel(100);
    expect(zoom()).toBe(100);
  });

  it("adds up a pinch's small movements", () => {
    for (let i = 0; i < 3; i++) wheel(-6);
    expect(zoom()).toBe(100);
    wheel(-6);
    expect(zoom()).toBe(110);
    // 4 is left over from the first step.
    for (let i = 0; i < 2; i++) wheel(-6);
    expect(zoom()).toBe(110);
    wheel(-6);
    expect(zoom()).toBe(125);
  });

  it("ends where it started after the same pinch out and back", () => {
    for (let i = 0; i < 23; i++) pinch(-3);
    expect(zoom()).toBe(150);
    for (let i = 0; i < 23; i++) pinch(3);
    expect(zoom()).toBe(100);
  });

  it("counts a pinch the same in small pieces and large ones", () => {
    for (let i = 0; i < 23; i++) pinch(-3);
    for (let i = 0; i < 8; i++) pinch(9);
    expect(zoom()).toBe(100);
  });

  it("takes exactly one step for each notch, whatever its size", () => {
    for (const notch of [91, 100, 120]) {
      useSettingsStore.setState({ zoom: 100 });
      stop();
      stop = watchZoom();
      for (const level of [110, 125, 150, 175]) {
        wheel(-notch);
        expect(zoom()).toBe(level);
      }
    }
  });

  it("takes one step for a notch at any zoom, divided by it or not", () => {
    for (const [from, to] of [[50, 67], [100, 110], [200, 175]]) {
      const direction = to > from ? -1 : 1;
      for (const notch of [100, 100 / (from / 100)]) {
        useSettingsStore.setState({ zoom: from });
        stop();
        stop = watchZoom();
        wheel(direction * notch);
        expect(zoom()).toBe(to);
      }
    }
  });

  it("starts again when the direction changes", () => {
    wheel(-15);
    wheel(15);
    expect(zoom()).toBe(100);
    wheel(5);
    expect(zoom()).toBe(90);
  });

  it("leaves a plain scroll alone", () => {
    const reached = vi.fn();
    target.addEventListener("wheel", reached);
    expect(wheel(-100, false).defaultPrevented).toBe(false);
    expect(reached).toHaveBeenCalledTimes(1);
    wheel(-100);
    expect(reached).toHaveBeenCalledTimes(1);
    target.removeEventListener("wheel", reached);
  });

  it("follows a pinch on a Mac", () => {
    expect(gesture("gesturestart", 1).defaultPrevented).toBe(true);
    expect(gesture("gesturechange", 1.1).defaultPrevented).toBe(true);
    expect(zoom()).toBe(100);
    gesture("gesturechange", 1.3);
    expect(zoom()).toBe(110);
    gesture("gesturestart", 1);
    gesture("gesturechange", 0.7);
    expect(zoom()).toBe(100);
  });

  it("does nothing before the settings are loaded, not even the webview's own zoom", () => {
    useSettingsStore.setState({ loaded: false });
    expect(key({ key: "=", ctrlKey: true }).defaultPrevented).toBe(true);
    expect(wheel(-100).defaultPrevented).toBe(true);
    expect(zoom()).toBe(100);
    expect(commands.setZoom).not.toHaveBeenCalled();
  });

  it("stops listening", () => {
    stop();
    expect(wheel(-100).defaultPrevented).toBe(false);
    expect(zoom()).toBe(100);
  });
});
