// @vitest-environment jsdom

import { fireEvent } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { blockReload } from "./blockReload";

describe("blockReload", () => {
  let stop: () => void;
  beforeEach(() => {
    stop = blockReload();
  });
  afterEach(() => {
    stop();
    document.body.innerHTML = "";
  });

  /** False when the webview's own action was prevented. */
  const key = (init: KeyboardEventInit) => fireEvent.keyDown(document.body, init);
  const menu = (html: string, selector: string) => {
    document.body.innerHTML = html;
    return fireEvent.contextMenu(document.querySelector(selector)!);
  };

  it("prevents every reload key, and lets it travel on", () => {
    let seen = 0;
    const count = () => seen++;
    document.body.addEventListener("keydown", count);
    const reloads: KeyboardEventInit[] = [
      { key: "F5" },
      { key: "F5", ctrlKey: true },
      { key: "F5", shiftKey: true },
      { key: "r", ctrlKey: true },
      { key: "r", metaKey: true },
      { key: "R", ctrlKey: true, shiftKey: true },
      // A Russian layout: the same key types another letter.
      { key: "к", keyCode: 82, ctrlKey: true },
    ];
    for (const init of reloads) expect(key(init), JSON.stringify(init)).toBe(false);
    expect(seen).toBe(reloads.length);
    document.body.removeEventListener("keydown", count);
  });

  it("leaves other keys alone", () => {
    expect(key({ key: "r" })).toBe(true);
    expect(key({ key: "s", ctrlKey: true })).toBe(true);
    // AltGr types characters.
    expect(key({ key: "r", ctrlKey: true, altKey: true })).toBe(true);
  });

  it("stops the page's own menu, but not a text field's or the terminal's", () => {
    expect(menu("<p>text</p>", "p")).toBe(false);
    expect(menu("<button>b</button>", "button")).toBe(false);
    expect(menu('<input type="checkbox">', "input")).toBe(false);
    expect(menu("<input>", "input")).toBe(true);
    expect(menu('<input type="password">', "input")).toBe(true);
    expect(menu("<textarea></textarea>", "textarea")).toBe(true);
    expect(menu('<div contenteditable="true"><span>code</span></div>', "span")).toBe(true);
    expect(menu('<div class="xterm"><div class="xterm-screen"></div></div>', ".xterm-screen")).toBe(true);
  });

  it("stops listening when cleaned up", () => {
    stop();
    expect(key({ key: "F5" })).toBe(true);
    expect(menu("<p>text</p>", "p")).toBe(true);
  });
});
