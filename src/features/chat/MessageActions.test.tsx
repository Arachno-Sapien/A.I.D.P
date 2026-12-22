// @vitest-environment jsdom

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MessageList } from "./MessageList";
import type { UiMessage } from "./store";

const user = (id: string, text: string): UiMessage => ({ id, role: "user", text, status: "complete" });
const reply = (id: string, text: string, more?: Partial<UiMessage>): UiMessage => ({
  id, role: "assistant", text, status: "complete", ...more,
});
const chat = [user("u1", "one"), reply("a1", "first"), user("u2", "two"), reply("a2", "second")];

const writeText = vi.fn().mockResolvedValue(undefined);
Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });

const onEdit = vi.fn();
const onTryAgain = vi.fn();
const list = (messages: UiMessage[], streaming = false) => (
  <MessageList messages={messages} streaming={streaming} onEdit={onEdit} onTryAgain={onTryAgain} />
);
const all = (name: string) => screen.queryAllByRole("button", { name });
const box = () => screen.queryByRole("textbox", { name: "Edit message" }) as HTMLTextAreaElement | null;
const openEditor = (index: number) => fireEvent.click(all("Edit message")[index]);
const warning = "The messages after this one will be removed.";

describe("message actions", () => {
  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
    vi.useRealTimers();
  });

  it("offers Copy on every message, Edit on the user's, Try again on the last reply", () => {
    render(list(chat));
    expect(all("Copy message")).toHaveLength(4);
    expect(all("Edit message")).toHaveLength(2);
    expect(all("Try again")).toHaveLength(1);
    fireEvent.click(all("Try again")[0]);
    expect(onTryAgain).toHaveBeenCalledWith(chat[3]);
  });

  it("without handlers there is only Copy", () => {
    render(<MessageList messages={chat} />);
    expect(all("Copy message")).toHaveLength(4);
    expect(all("Edit message")).toHaveLength(0);
    expect(all("Try again")).toHaveLength(0);
  });

  it("while a reply streams only Copy stays", () => {
    render(list(chat, true));
    expect(all("Copy message")).toHaveLength(4);
    expect(all("Edit message")).toHaveLength(0);
    expect(all("Try again")).toHaveLength(0);
  });

  it.each([{ status: "error" as const }, { parts: [] }])("no Try again on %o", (more) => {
    render(list([user("u1", "one"), reply("a1", "x", more)]));
    expect(all("Try again")).toHaveLength(0);
  });

  it("copies the text parts of a reply with tool steps, and says so for two seconds", async () => {
    vi.useFakeTimers();
    render(
      list([
        reply("a1", "AB", {
          parts: [
            { kind: "text", text: "A" },
            { kind: "step", step: { id: 1, needsAnswer: false, action: { tool: "readFile", path: "x" } } },
            { kind: "text", text: "B" },
          ],
        }),
      ]),
    );
    await act(async () => fireEvent.click(all("Copy message")[0]));
    expect(writeText).toHaveBeenCalledWith("A\n\nB");
    expect(all("Copied")).toHaveLength(1);
    act(() => void vi.advanceTimersByTime(2000));
    expect(all("Copied")).toHaveLength(0);
  });

  it("does not claim Copied when the clipboard is refused", async () => {
    writeText.mockRejectedValueOnce(new Error("no"));
    render(list([user("u1", "one")]));
    await act(async () => fireEvent.click(all("Copy message")[0]));
    expect(all("Copied")).toHaveLength(0);
  });

  it("edits in place: Enter sends, Shift+Enter does not, and it warns about later messages", () => {
    render(list(chat));
    openEditor(0);
    expect(box()!.value).toBe("one");
    expect(document.activeElement).toBe(box());
    expect(screen.getByText(warning)).toBeTruthy();
    fireEvent.change(box()!, { target: { value: "uno" } });
    fireEvent.keyDown(box()!, { key: "Enter", shiftKey: true });
    expect(onEdit).not.toHaveBeenCalled();
    fireEvent.keyDown(box()!, { key: "Enter" });
    expect(onEdit).toHaveBeenCalledWith(chat[0], "uno");
  });

  it("keeps the draft when Edit is clicked again", () => {
    render(list(chat));
    openEditor(0);
    fireEvent.change(box()!, { target: { value: "uno" } });
    openEditor(0);
    expect(box()!.value).toBe("uno");
  });

  it("does not warn when only its reply follows", () => {
    render(list(chat));
    openEditor(1);
    expect(screen.queryByText(warning)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    expect(onEdit).toHaveBeenCalledWith(chat[2], "two");
  });

  it.each(["Escape", "Cancel"])("%s leaves the message as it was, focus back on Edit", (how) => {
    render(list(chat));
    openEditor(0);
    if (how === "Escape") fireEvent.keyDown(box()!, { key: "Escape" });
    else fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(box()).toBeNull();
    expect(document.activeElement).toBe(all("Edit message")[0]);
    expect(onEdit).not.toHaveBeenCalled();
  });

  it("keeps the draft while the row is scrolled away, and drops it with another chat", () => {
    const long = Array.from({ length: 60 }, (_, i) => user(`m${i}`, `text ${i}`));
    const { rerender, container } = render(list(long));
    const scroller = container.firstElementChild as HTMLElement;
    // Start at the top, edit the first message, then go far away and back.
    const scrollTo = (top: number) =>
      act(() => {
        scroller.scrollTop = top;
        fireEvent.scroll(scroller);
      });
    scrollTo(0);
    openEditor(0);
    fireEvent.change(box()!, { target: { value: "draft" } });
    scrollTo(5000);
    expect(box()).toBeNull();
    scrollTo(0);
    expect(box()!.value).toBe("draft");

    rerender(list([user("other", "x")]));
    rerender(list(long));
    scrollTo(0);
    expect(box()).toBeNull();
  });
});
