// @vitest-environment jsdom

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    setUnsaved: vi.fn().mockResolvedValue(undefined),
    readFile: vi.fn(),
    writeFile: vi.fn(),
  },
}));

import { commands } from "../../lib/bindings";
import { buffers } from "./buffers";
import { createState } from "./cm";
import { EditorPane } from "./EditorPane";
import { useWorkspaceStore } from "./store";

describe("EditorPane", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    buffers.clear();
    useWorkspaceStore.setState({
      tabs: [],
      active: null,
      conflict: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("keeps CodeMirror's layers (panels are z-index 300) under dialogs and menus", () => {
    buffers.set("a.ts", createState("const a = 1;", "a.ts"));
    useWorkspaceStore.setState({
      tabs: [
        {
          path: "a.ts",
          name: "a.ts",
          version: "v1",
          lineEnding: "lf",
          hasBom: false,
          isSecret: false,
          dirty: false,
        },
      ],
      active: "a.ts",
    });
    const { container } = render(<EditorPane />);
    const editor = container.querySelector(".cm-editor")?.parentElement;
    // `isolate` makes the editor its own stacking context.
    expect(editor?.classList.contains("isolate")).toBe(true);
  });

  it("open files are tabs a keyboard or screen reader can pick", () => {
    buffers.set("a.ts", createState("a", "a.ts"));
    buffers.set("b.ts", createState("b", "b.ts"));
    const file = (path: string) => ({
      path, name: path, version: "v1", lineEnding: "lf" as const, hasBom: false, isSecret: false, dirty: false,
    });
    useWorkspaceStore.setState({ tabs: [file("a.ts"), file("b.ts")], active: "a.ts" });

    render(<EditorPane />);
    expect(screen.getByRole("tablist", { name: "Open files" })).toBeDefined();
    const b = screen.getByRole("tab", { name: "b.ts" });
    expect(screen.getByRole("tab", { name: "a.ts" }).getAttribute("aria-selected")).toBe("true");
    expect(b.getAttribute("aria-selected")).toBe("false");
    expect(b.tagName).toBe("BUTTON");
    expect(b.querySelector("button")).toBeNull();

    fireEvent.click(b);
    expect(useWorkspaceStore.getState().active).toBe("b.ts");
  });

  it("tabs render dirty dots, clicking close on a dirty tab asks to discard", () => {
    const stateA = createState("const a = 1;", "a.ts");
    buffers.set("a.ts", stateA);

    useWorkspaceStore.setState({
      tabs: [
        {
          path: "a.ts",
          name: "a.ts",
          version: "v1",
          lineEnding: "lf",
          hasBom: false,
          isSecret: false,
          dirty: true,
        },
      ],
      active: "a.ts",
    });

    render(<EditorPane />);

    // Check dirty indicator dot
    expect(screen.getByTestId("dirty-dot-a.ts")).toBeDefined();

    // Click close on dirty tab
    const closeBtn = screen.getByRole("button", { name: "Close a.ts" });
    fireEvent.click(closeBtn);

    // Prompt to discard changes appears
    expect(screen.getByText("Discard unsaved changes to a.ts?")).toBeDefined();

    // Clicking Discard removes tab
    const discardBtn = screen.getByRole("button", { name: "Discard" });
    fireEvent.click(discardBtn);

    expect(useWorkspaceStore.getState().tabs).toHaveLength(0);
  });

  const file = (path: string, text: string, version = "v1") => ({
    status: "ok" as const,
    data: {
      path,
      text,
      version,
      lineEnding: "lf" as const,
      hasBom: false,
      isSecret: false,
    },
  });

  it("shows the new text after a reload", async () => {
    vi.mocked(commands.readFile)
      .mockResolvedValueOnce(file("a.ts", "old"))
      .mockResolvedValueOnce(file("a.ts", "new", "v2"));
    await useWorkspaceStore.getState().openFile("a.ts");

    const { container } = render(<EditorPane />);
    expect(container.querySelector(".cm-content")?.textContent).toBe("old");

    await act(async () => {
      await useWorkspaceStore.getState().reload("a.ts");
    });
    expect(container.querySelector(".cm-content")?.textContent).toBe("new");
  });

  it("shows a newly opened file after the last tab was closed", async () => {
    vi.mocked(commands.readFile).mockImplementation(async (p) => file(p, p));
    await useWorkspaceStore.getState().openFile("a.ts");
    const { container } = render(<EditorPane />);

    act(() => {
      useWorkspaceStore.getState().closeTab("a.ts");
    });
    await act(async () => {
      await useWorkspaceStore.getState().openFile("b.ts");
    });

    expect(container.querySelector(".cm-content")?.textContent).toBe("b.ts");
  });
});


describe("EditorPane discard question", () => {
  afterEach(() => {
    cleanup();
  });

  it("names the file, and goes when another tab is shown", () => {
    buffers.clear();
    const file = (path: string, dirty: boolean) => {
      buffers.set(path, createState("a", path));
      return { path, name: path, version: "v1", lineEnding: "lf" as const, hasBom: false, isSecret: false, dirty };
    };
    useWorkspaceStore.setState({ tabs: [file("a.ts", true), file("b.ts", false)], active: "a.ts", conflict: null });
    render(<EditorPane />);

    fireEvent.click(screen.getByRole("button", { name: "Close a.ts" }));
    expect(screen.getByText("Discard unsaved changes to a.ts?")).toBeDefined();

    fireEvent.click(screen.getByRole("tab", { name: "b.ts" }));
    expect(screen.queryByRole("button", { name: "Discard" })).toBeNull();
  });
});
