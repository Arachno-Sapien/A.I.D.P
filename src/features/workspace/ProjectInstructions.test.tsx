// @vitest-environment jsdom

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    projectInstructions: vi.fn(),
    followInstructions: vi.fn(),
    writeFile: vi.fn().mockResolvedValue({ status: "ok", data: "v2" }),
    readFile: vi.fn().mockResolvedValue({ status: "error", error: { kind: "notFound" } }),
    listDir: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    setUnsaved: vi.fn().mockResolvedValue(undefined),
    stopReply: vi.fn().mockResolvedValue(undefined),
    closeFolder: vi.fn().mockResolvedValue(undefined),
    recentFolders: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage = (_: unknown) => {};
  },
}));

import { commands, type InstructionsState } from "../../lib/bindings";
import { agentHooks } from "./agent";
import { buffers } from "./buffers";
import { createState } from "./cm";
import { FollowInstructions, ProjectInstructions } from "./ProjectInstructions";
import { useWorkspaceStore } from "./store";

const answer = (state: InstructionsState, file = "AGENTS.md") => ({
  status: "ok" as const,
  data: { file, hash: "abc", state },
});

const openFile = vi.fn();
const realOpenFile = useWorkspaceStore.getState().openFile;

async function show(state: InstructionsState, file?: string) {
  vi.mocked(commands.projectInstructions).mockResolvedValue(answer(state, file));
  render(
    <>
      <FollowInstructions />
      <ProjectInstructions />
    </>,
  );
  await act(async () => {});
}

const button = (name: string) => screen.queryByRole("button", { name });
const box = () => screen.queryByRole("checkbox") as HTMLInputElement | null;
const asked = () => vi.mocked(commands.projectInstructions).mock.calls.length;

describe("ProjectInstructions", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(commands.followInstructions).mockResolvedValue({ status: "ok", data: null });
    useWorkspaceStore.setState({
      info: { name: "app", path: "/app", isGit: true },
      instructions: null,
      instructionsError: null,
      instructionsRewritten: false,
      reviewDiff: null,
      tabs: [],
      proposal: null,
      openFile,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("asks about a new file, with no alert and no tick box", async () => {
    await show("new");
    expect(
      screen.getByText("This folder has an AGENTS.md: instructions for AI tools."),
    ).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(box()).toBeNull();
  });

  it("asks again about a changed file, and names CLAUDE.md", async () => {
    await show("changed", "CLAUDE.md");
    expect(screen.getByText("CLAUDE.md has changed since you said yes.")).toBeTruthy();
    cleanup();
    await show("new", "CLAUDE.md");
    expect(
      screen.getByText("This folder has a CLAUDE.md: instructions for AI tools."),
    ).toBeTruthy();
  });

  it("opens the file with Read it", async () => {
    await show("new");
    await act(async () => fireEvent.click(button("Read it")!));
    expect(openFile).toHaveBeenCalledWith("AGENTS.md");
    expect(commands.followInstructions).not.toHaveBeenCalled();
  });

  it.each([
    ["Follow", true, "followed"],
    ["Don't follow", false, "off"],
  ] as const)("%s sends the hash it was shown", async (name, yes, after) => {
    await show("new");
    vi.mocked(commands.projectInstructions).mockResolvedValue(answer(after));
    await act(async () => fireEvent.click(button(name)!));
    expect(commands.followInstructions).toHaveBeenCalledWith("abc", yes);
    expect(button("Follow")).toBeNull();
    expect(box()!.checked).toBe(yes);
  });

  it.each(["Follow", "Don't follow"])("%s moves the focus to the tick box", async (name) => {
    await show("new");
    vi.mocked(commands.projectInstructions).mockResolvedValue(
      answer(name === "Follow" ? "followed" : "off"),
    );
    await act(async () => fireEvent.click(button(name)!));
    await vi.waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it("ignores an answer's result once another folder is open", async () => {
    await show("new");
    let finish: (v: any) => void = () => {};
    vi.mocked(commands.followInstructions).mockReturnValue(new Promise((r) => (finish = r)));
    fireEvent.click(button("Follow")!);
    await act(async () =>
      useWorkspaceStore.setState({ info: { name: "b", path: "/b", isGit: true } }),
    );
    const before = asked();
    await act(async () => finish({ status: "error", error: { kind: "changedOnDisk" } }));
    expect(screen.queryByText("This file changed on disk.")).toBeNull();
    expect(asked()).toBe(before);
  });

  const again = "AGENTS.md has changed again. Read it before you say yes.";
  const focus = () => act(async () => void window.dispatchEvent(new Event("focus")));
  const rewrite = (hash: string, state: InstructionsState = "new") =>
    vi.mocked(commands.projectInstructions).mockResolvedValue({
      status: "ok",
      data: { file: "AGENTS.md", hash, state },
    });

  it("says when the text changed again while the question was up", async () => {
    await show("new");
    await focus();
    expect(screen.queryByText(again)).toBeNull();
    rewrite("def", "changed");
    await focus();
    expect(screen.getByText(again)).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    // It stays until they answer.
    await focus();
    expect(screen.getByText(again)).toBeTruthy();

    rewrite("def", "followed");
    await act(async () => fireEvent.click(button("Follow")!));
    rewrite("ghi", "changed");
    await focus();
    expect(screen.queryByText(again)).toBeNull();
  });

  it("forgets it when another folder opens", async () => {
    await show("new");
    rewrite("def");
    await focus();
    act(() => useWorkspaceStore.setState({ instructionsRewritten: true }));
    await act(async () => useWorkspaceStore.getState().forceCloseFolder());
    expect(useWorkspaceStore.getState().instructionsRewritten).toBe(false);
  });

  it("ticking the box and getting the question back keeps the keyboard", async () => {
    await show("off");
    vi.mocked(commands.projectInstructions).mockResolvedValue(answer("new"));
    await act(async () => fireEvent.click(box()!));
    expect(commands.followInstructions).toHaveBeenCalledWith("abc", true);
    expect(box()).toBeNull();
    await vi.waitFor(() => expect(document.activeElement).toBe(button("Read it")));
  });

  it("a press on Follow can't carry over to a text that arrived during it", async () => {
    await show("new");
    const pressed = button("Follow")!;
    rewrite("def");
    await focus();
    expect(pressed.isConnected).toBe(false);
    expect(button("Follow")).toBeTruthy();
  });

  describe("Read it", () => {
    const onDisk = (text: string) =>
      vi.mocked(commands.readFile).mockResolvedValue({
        status: "ok",
        data: { path: "AGENTS.md", text, version: "v2", lineEnding: "lf", hasBom: false, isSecret: false },
      });
    const openTab = (dirty: boolean) => {
      buffers.set("AGENTS.md", createState("old", "AGENTS.md"));
      useWorkspaceStore.setState({
        tabs: [
          {
            path: "AGENTS.md", name: "AGENTS.md", version: "v1", lineEnding: "lf",
            hasBom: false, isSecret: false, dirty,
          },
        ],
      });
    };
    const read = async () => {
      useWorkspaceStore.setState({ openFile: realOpenFile, active: null });
      await show("new");
      await act(async () => fireEvent.click(button("Read it")!));
    };
    const unsaved = "You have unsaved changes in AGENTS.md. A.I.D.P follows the saved file.";

    afterEach(() => buffers.clear());

    it("shows the disk's text in a tab that was already open", async () => {
      openTab(false);
      onDisk("new on disk");
      useWorkspaceStore.setState({ reviewDiff: "AGENTS.md" });
      await read();
      expect(buffers.text("AGENTS.md")).toBe("new on disk");
      expect(useWorkspaceStore.getState().active).toBe("AGENTS.md");
      // A review diff would be shown in the editor's place.
      expect(useWorkspaceStore.getState().reviewDiff).toBeNull();
      expect(screen.queryByText(unsaved)).toBeNull();
    });

    it("keeps unsaved changes, and says the saved file is what counts", async () => {
      openTab(true);
      onDisk("new on disk");
      await read();
      expect(buffers.text("AGENTS.md")).toBe("old");
      expect(useWorkspaceStore.getState().active).toBe("AGENTS.md");
      expect(screen.getByText(unsaved)).toBeTruthy();
    });

    it("opens a file that has no tab", async () => {
      onDisk("new on disk");
      await read();
      expect(buffers.text("AGENTS.md")).toBe("new on disk");
      expect(useWorkspaceStore.getState().active).toBe("AGENTS.md");
    });
  });

  it.each([
    ["followed", true],
    ["off", false],
  ] as const)("shows a tick box when %s", async (state, ticked) => {
    await show(state);
    expect(screen.getByRole("checkbox", { name: "Follow AGENTS.md" })).toBeTruthy();
    expect(box()!.checked).toBe(ticked);
    expect(button("Follow")).toBeNull();
    await act(async () => fireEvent.click(box()!));
    expect(commands.followInstructions).toHaveBeenCalledWith("abc", !ticked);
  });

  it("says why a file with hidden characters isn't followed", async () => {
    await show("hidden");
    expect(
      screen.getByText("AGENTS.md has hidden characters, so A.I.D.P won't follow it."),
    ).toBeTruthy();
    expect(button("Follow")).toBeNull();
    expect(box()).toBeNull();
  });

  it("shows nothing without a file", async () => {
    vi.mocked(commands.projectInstructions).mockResolvedValue({ status: "ok", data: null });
    const { container } = render(<ProjectInstructions />);
    await act(async () => {});
    expect(container.textContent).toBe("");
  });

  it("shows a refusal and asks again", async () => {
    await show("new");
    vi.mocked(commands.followInstructions).mockResolvedValue({
      status: "error",
      error: { kind: "changedOnDisk" },
    });
    vi.mocked(commands.projectInstructions).mockResolvedValue({
      status: "ok",
      data: { file: "AGENTS.md", hash: "def", state: "new" },
    });
    await act(async () => fireEvent.click(button("Follow")!));
    expect(screen.getByText("This file changed on disk.")).toBeTruthy();
    expect(useWorkspaceStore.getState().instructions?.hash).toBe("def");
  });

  it("asks again when the window gets the focus and when another folder opens", async () => {
    await show("new");
    expect(asked()).toBe(1);
    await act(async () => void window.dispatchEvent(new Event("focus")));
    expect(asked()).toBe(2);
    await act(async () =>
      useWorkspaceStore.setState({ info: { name: "b", path: "/b", isGit: true } }),
    );
    expect(asked()).toBe(3);
  });

  it("asks again after that file is saved, not another one", async () => {
    const tab = (path: string) => ({
      path,
      name: path,
      version: "v1",
      lineEnding: "lf" as const,
      hasBom: false,
      isSecret: false,
      dirty: true,
    });
    useWorkspaceStore.setState({ tabs: [tab("AGENTS.md"), tab("a.ts")] });
    buffers.set("AGENTS.md", createState("x", "AGENTS.md"));
    buffers.set("a.ts", createState("x", "a.ts"));
    await useWorkspaceStore.getState().save("a.ts");
    expect(asked()).toBe(0);
    await useWorkspaceStore.getState().save("AGENTS.md");
    expect(asked()).toBe(1);
  });

  it("asks again after the agent writes that file", async () => {
    vi.mocked(commands.projectInstructions).mockResolvedValue(answer("changed"));
    agentHooks.onToolResult!({
      id: 1,
      needsAnswer: true,
      action: { tool: "editFile", path: "AGENTS.md", before: "a", after: "b" },
      outcome: { status: "ok", summary: "" },
    });
    await act(async () => {});
    expect(asked()).toBe(1);
  });
});
