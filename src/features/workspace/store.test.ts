import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { language } from "@codemirror/language";

vi.mock("../../lib/bindings", () => ({
  commands: {
    openFolder: vi.fn(),
    recentFolders: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    openRecent: vi.fn(),
    closeFolder: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    listDir: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    readFile: vi.fn(),
    writeFile: vi.fn(),
    newFile: vi.fn(),
    newFolder: vi.fn(),
    renameEntry: vi.fn(),
    deleteEntry: vi.fn(),
    setUnsaved: vi.fn().mockResolvedValue(undefined),
    answerTool: vi.fn().mockResolvedValue(true),
    stopReply: vi.fn().mockResolvedValue(undefined),
    listConversations: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    loadMessages: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    createConversation: vi.fn().mockResolvedValue({
      status: "ok",
      data: { id: 1, title: "test", workspacePath: null, updatedAt: 100 },
    }),
    deleteConversation: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    appendMessage: vi.fn().mockResolvedValue({ status: "ok", data: 1 }),
  },
}));

import { commands } from "../../lib/bindings";
import { buffers } from "./buffers";
import { useWorkspaceChatStore } from "./chatStore";
import { createState } from "./cm";
import { useWorkspaceStore } from "./store";

const tab = (path: string, dirty: boolean) => ({
  path,
  name: path.split("/").pop() ?? path,
  version: "v1",
  lineEnding: "lf" as const,
  hasBom: false,
  isSecret: false,
  dirty,
});

describe("useWorkspaceStore", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useWorkspaceStore.setState({
      info: null,
      recent: [],
      children: {},
      expanded: {},
      error: null,
      tabs: [],
      active: null,
      conflict: null,
      proposal: null,
      gitWarned: false,
      needsGitConfirm: false,
      dirtyPrompt: null,
    });
  });

  it("openFolder keeps the state when cancelled", async () => {
    const existingInfo = {
      name: "existing",
      path: "/existing",
      isGit: true,
    };
    useWorkspaceStore.setState({ info: existingInfo });

    vi.mocked(commands.openFolder).mockResolvedValueOnce({
      status: "ok",
      data: null,
    });

    await useWorkspaceStore.getState().openFolder();

    expect(useWorkspaceStore.getState().info).toEqual(existingInfo);
  });

  it("toggleDir loads a folder once", async () => {
    useWorkspaceStore.setState({
      info: { name: "test", path: "/test", isGit: true },
      children: { "": [{ name: "src", path: "src", isDir: true }] },
    });

    vi.mocked(commands.listDir).mockResolvedValueOnce({
      status: "ok",
      data: [{ name: "a.ts", path: "src/a.ts", isDir: false }],
    });

    // First toggle: expands and loads
    await useWorkspaceStore.getState().toggleDir("src");
    expect(commands.listDir).toHaveBeenCalledTimes(1);
    expect(commands.listDir).toHaveBeenCalledWith("src");
    expect(useWorkspaceStore.getState().expanded["src"]).toBe(true);
    expect(useWorkspaceStore.getState().children["src"]).toEqual([
      { name: "a.ts", path: "src/a.ts", isDir: false },
    ]);

    // Second toggle: collapses without reloading
    await useWorkspaceStore.getState().toggleDir("src");
    expect(commands.listDir).toHaveBeenCalledTimes(1);
    expect(useWorkspaceStore.getState().expanded["src"]).toBeUndefined();

    // Third toggle: expands using cached children, no new listDir call
    await useWorkspaceStore.getState().toggleDir("src");
    expect(commands.listDir).toHaveBeenCalledTimes(1);
    expect(useWorkspaceStore.getState().expanded["src"]).toBe(true);
  });

  it("loads recent folders on loadRecent", async () => {
    vi.mocked(commands.recentFolders).mockResolvedValueOnce({
      status: "ok",
      data: ["/path/1", "/path/2"],
    });

    await useWorkspaceStore.getState().loadRecent();
    expect(useWorkspaceStore.getState().recent).toEqual(["/path/1", "/path/2"]);
  });

  it("openRecent loads the folder and root listing", async () => {
    vi.mocked(commands.openRecent).mockResolvedValueOnce({
      status: "ok",
      data: { name: "my-project", path: "/my-project", isGit: true },
    });
    vi.mocked(commands.listDir).mockResolvedValueOnce({
      status: "ok",
      data: [{ name: "package.json", path: "package.json", isDir: false }],
    });
    vi.mocked(commands.recentFolders).mockResolvedValueOnce({
      status: "ok",
      data: ["/my-project"],
    });

    await useWorkspaceStore.getState().openRecent("/my-project");

    expect(useWorkspaceStore.getState().info).toEqual({
      name: "my-project",
      path: "/my-project",
      isGit: true,
    });
    expect(useWorkspaceStore.getState().children[""]).toEqual([
      { name: "package.json", path: "package.json", isDir: false },
    ]);
  });

  it("closeFolder clears info, children, and expanded", async () => {
    useWorkspaceStore.setState({
      info: { name: "test", path: "/test", isGit: true },
      children: { "": [{ name: "a", path: "a", isDir: false }] },
      expanded: { src: true },
    });

    vi.mocked(commands.closeFolder).mockResolvedValueOnce({
      status: "ok",
      data: null,
    });

    await useWorkspaceStore.getState().closeFolder();

    const state = useWorkspaceStore.getState();
    expect(state.info).toBeNull();
    expect(state.children).toEqual({});
    expect(state.expanded).toEqual({});
  });

  it("refreshTree reloads root and all expanded folders", async () => {
    useWorkspaceStore.setState({
      info: { name: "test", path: "/test", isGit: true },
      expanded: { src: true, "src/components": true },
      children: {
        "": [{ name: "src", path: "src", isDir: true }],
        src: [{ name: "components", path: "src/components", isDir: true }],
      },
    });

    vi.mocked(commands.listDir).mockResolvedValue({
      status: "ok",
      data: [],
    });

    await useWorkspaceStore.getState().refreshTree();

    expect(commands.listDir).toHaveBeenCalledWith("");
    expect(commands.listDir).toHaveBeenCalledWith("src");
    expect(commands.listDir).toHaveBeenCalledWith("src/components");
  });

  it("openFile activates an already-open tab without re-reading", async () => {
    vi.mocked(commands.readFile).mockResolvedValue({
      status: "ok",
      data: {
        path: "a.ts",
        text: "hello",
        version: "v1",
        lineEnding: "lf",
        hasBom: false,
        isSecret: false,
      },
    });

    await useWorkspaceStore.getState().openFile("a.ts");
    expect(commands.readFile).toHaveBeenCalledTimes(1);
    expect(useWorkspaceStore.getState().tabs).toHaveLength(1);
    expect(useWorkspaceStore.getState().active).toBe("a.ts");

    await useWorkspaceStore.getState().openFile("a.ts");
    expect(commands.readFile).toHaveBeenCalledTimes(1);
    expect(useWorkspaceStore.getState().tabs).toHaveLength(1);
    expect(useWorkspaceStore.getState().active).toBe("a.ts");
  });

  it("opening the same file twice at once makes one tab", async () => {
    // A double-click sends two opens before the first read comes back.
    vi.mocked(commands.readFile).mockResolvedValue({
      status: "ok",
      data: { path: "a.ts", text: "x", version: "v1", lineEnding: "lf", hasBom: false, isSecret: false },
    });
    const store = useWorkspaceStore.getState();
    await Promise.all([store.openFile("a.ts"), store.openFile("a.ts")]);

    expect(useWorkspaceStore.getState().tabs.map((t) => t.path)).toEqual(["a.ts"]);
  });

  it("a second save waits for the first, so it isn't taken for a change on disk", async () => {
    // Ctrl+S held down: each save must carry the version the one before it wrote.
    buffers.open("a.ts", createState("x", "a.ts"));
    useWorkspaceStore.setState({ tabs: [tab("a.ts", true)], active: "a.ts" });
    let version = 1;
    vi.mocked(commands.writeFile).mockImplementation(async (req) => {
      if (req.expectedVersion !== `v${version}`) {
        return { status: "error", error: { kind: "changedOnDisk" } } as never;
      }
      version += 1;
      return { status: "ok", data: `v${version}` };
    });
    const store = useWorkspaceStore.getState();
    await Promise.all([store.save("a.ts"), store.save("a.ts")]);

    expect(commands.writeFile).toHaveBeenCalledTimes(2);
    expect(useWorkspaceStore.getState().conflict).toBeNull();
    expect(useWorkspaceStore.getState().tabs[0]?.version).toBe("v3");
  });

  it("opening a code file loads its language, so it is coloured", async () => {
    vi.mocked(commands.readFile).mockResolvedValue({
      status: "ok",
      data: {
        path: "lib.py",
        text: "def f():\n    return 1\n",
        version: "v1",
        lineEnding: "lf",
        hasBom: false,
        isSecret: false,
      },
    });
    await useWorkspaceStore.getState().openFile("lib.py");
    expect(buffers.get("lib.py")?.facet(language)?.name).toBe("python");
  });

  it("a new file shows in the tree, with its folders opened, and opens in a tab", async () => {
    vi.mocked(commands.newFile).mockResolvedValue({ status: "ok", data: "src/util/date.ts" });
    vi.mocked(commands.readFile).mockResolvedValue({
      status: "ok",
      data: {
        path: "src/util/date.ts",
        text: "",
        version: "v1",
        lineEnding: "lf",
        hasBom: false,
        isSecret: false,
      },
    });

    expect(await useWorkspaceStore.getState().create("file", "src/util/date.ts")).toBeNull();

    expect(commands.newFile).toHaveBeenCalledWith("src/util/date.ts");
    const { expanded, active } = useWorkspaceStore.getState();
    expect(expanded).toEqual({ src: true, "src/util": true });
    for (const folder of ["", "src", "src/util"]) {
      expect(commands.listDir).toHaveBeenCalledWith(folder);
    }
    expect(active).toBe("src/util/date.ts");
  });

  it("a new folder shows in the tree, opened", async () => {
    vi.mocked(commands.newFolder).mockResolvedValue({ status: "ok", data: "docs/notes" });

    expect(await useWorkspaceStore.getState().create("folder", "docs/notes")).toBeNull();

    expect(useWorkspaceStore.getState().expanded).toEqual({ docs: true, "docs/notes": true });
    expect(commands.readFile).not.toHaveBeenCalled();
  });

  it("a name that's taken comes back as a message and changes nothing", async () => {
    vi.mocked(commands.newFile).mockResolvedValue({
      status: "error",
      error: { kind: "alreadyExists" },
    });

    expect(await useWorkspaceStore.getState().create("file", "a.ts")).toBe(
      "A file or folder with that name already exists.",
    );
    expect(useWorkspaceStore.getState().expanded).toEqual({});
    expect(useWorkspaceStore.getState().tabs).toEqual([]);
  });

  describe("rename, move and delete", () => {
    const fileOnDisk = (path: string) => ({
      status: "ok" as const,
      data: { path, text: "x", version: "v1", lineEnding: "lf" as const, hasBom: false, isSecret: false },
    });
    beforeEach(() => {
      vi.mocked(commands.readFile).mockImplementation(async (path) => fileOnDisk(path));
    });
    afterEach(() => {
      vi.mocked(commands.readFile).mockReset();
      buffers.clear();
    });

    it("renaming an open file renames its tab and keeps it active", async () => {
      await useWorkspaceStore.getState().openFile("src/a.ts");
      useWorkspaceStore.setState({ expanded: { src: true } });
      vi.mocked(commands.renameEntry).mockResolvedValue({ status: "ok", data: "src/b.ts" });

      expect(await useWorkspaceStore.getState().move("src/a.ts", "src/b.ts")).toBeNull();

      expect(commands.renameEntry).toHaveBeenCalledWith("src/a.ts", "src/b.ts");
      const { tabs, active } = useWorkspaceStore.getState();
      expect(tabs.map((t) => t.path)).toEqual(["src/b.ts"]);
      expect(active).toBe("src/b.ts");
      expect(buffers.get("src/a.ts")).toBeUndefined();
    });

    it("moving a folder carries its open tabs and open subfolders", async () => {
      await useWorkspaceStore.getState().openFile("src/util/d.ts");
      await useWorkspaceStore.getState().openFile("other.ts");
      useWorkspaceStore.setState({ expanded: { src: true, "src/util": true } });
      vi.mocked(commands.renameEntry).mockResolvedValue({ status: "ok", data: "lib/util" });

      expect(await useWorkspaceStore.getState().move("src/util", "lib/util")).toBeNull();

      const { tabs, active, expanded } = useWorkspaceStore.getState();
      expect(tabs.map((t) => t.path).sort()).toEqual(["lib/util/d.ts", "other.ts"]);
      expect(active).toBe("other.ts");
      expect(expanded).toEqual({ src: true, lib: true, "lib/util": true });
      expect(commands.listDir).toHaveBeenCalledWith("lib/util");
    });

    it("deleting a folder closes its tabs and forgets its open subfolders", async () => {
      await useWorkspaceStore.getState().openFile("src/util/d.ts");
      await useWorkspaceStore.getState().openFile("other.ts");
      useWorkspaceStore.setState({ expanded: { src: true, "src/util": true } });
      vi.mocked(commands.deleteEntry).mockResolvedValue({ status: "ok", data: null });

      expect(await useWorkspaceStore.getState().remove("src/util")).toBeNull();

      expect(commands.deleteEntry).toHaveBeenCalledWith("src/util");
      const { tabs, expanded } = useWorkspaceStore.getState();
      expect(tabs.map((t) => t.path)).toEqual(["other.ts"]);
      expect(expanded).toEqual({ src: true });
      expect(commands.listDir).toHaveBeenCalledWith("src");
    });

    it("leaves unsaved changes and a proposed change alone", async () => {
      useWorkspaceStore.setState({ tabs: [tab("src/a.ts", true)] });
      const saveFirst = "Save or close a.ts first: it has unsaved changes.";
      expect(await useWorkspaceStore.getState().move("src", "lib")).toBe(saveFirst);
      expect(await useWorkspaceStore.getState().remove("src/a.ts")).toBe(saveFirst);

      useWorkspaceStore.setState({
        tabs: [],
        proposal: { path: "src/b.ts", original: "", proposed: "x" },
      });
      expect(await useWorkspaceStore.getState().remove("src")).toBe(
        "Accept or reject the proposed change to b.ts first.",
      );
      // A sibling whose name starts the same is not inside.
      vi.mocked(commands.deleteEntry).mockResolvedValue({ status: "ok", data: null });
      expect(await useWorkspaceStore.getState().remove("sr")).toBeNull();

      expect(commands.renameEntry).not.toHaveBeenCalled();
      expect(commands.deleteEntry).toHaveBeenCalledTimes(1);
      expect(commands.deleteEntry).toHaveBeenCalledWith("sr");
    });

    it("a failed move comes back as a message and changes nothing", async () => {
      useWorkspaceStore.setState({ expanded: { src: true } });
      vi.mocked(commands.renameEntry).mockResolvedValue({
        status: "error",
        error: { kind: "intoItself" },
      });
      expect(await useWorkspaceStore.getState().move("src", "src/inner/src")).toBe(
        "A folder can't be moved into itself or a folder inside it.",
      );
      expect(useWorkspaceStore.getState().expanded).toEqual({ src: true });
    });
  });

  it("save sends expectedVersion, clears dirty on success", async () => {
    vi.mocked(commands.readFile).mockResolvedValueOnce({
      status: "ok",
      data: {
        path: "a.ts",
        text: "hello",
        version: "v1",
        lineEnding: "lf",
        hasBom: false,
        isSecret: false,
      },
    });
    vi.mocked(commands.writeFile).mockResolvedValueOnce({
      status: "ok",
      data: "v2",
    });

    await useWorkspaceStore.getState().openFile("a.ts");
    useWorkspaceStore.getState().setDirty("a.ts", true);
    expect(useWorkspaceStore.getState().tabs[0]?.dirty).toBe(true);

    await useWorkspaceStore.getState().save("a.ts");

    expect(commands.writeFile).toHaveBeenCalledWith({
      path: "a.ts",
      text: "hello",
      lineEnding: "lf",
      hasBom: false,
      expectedVersion: "v1",
    });

    expect(useWorkspaceStore.getState().tabs[0]?.dirty).toBe(false);
    expect(useWorkspaceStore.getState().tabs[0]?.version).toBe("v2");
  });

  it("save with ChangedOnDisk sets the conflict bar, keeps dirty", async () => {
    vi.mocked(commands.readFile).mockResolvedValueOnce({
      status: "ok",
      data: {
        path: "a.ts",
        text: "hello",
        version: "v1",
        lineEnding: "lf",
        hasBom: false,
        isSecret: false,
      },
    });
    vi.mocked(commands.writeFile).mockResolvedValueOnce({
      status: "error",
      error: { kind: "changedOnDisk" },
    });

    await useWorkspaceStore.getState().openFile("a.ts");
    useWorkspaceStore.getState().setDirty("a.ts", true);

    await useWorkspaceStore.getState().save("a.ts");

    expect(useWorkspaceStore.getState().tabs[0]?.dirty).toBe(true);
    expect(useWorkspaceStore.getState().conflict).toEqual({
      path: "a.ts",
      kind: "changedOnDisk",
    });
  });

  it("reload drops dirty changes, re-reads the file, clears conflict", async () => {
    vi.mocked(commands.readFile)
      .mockResolvedValueOnce({
        status: "ok",
        data: {
          path: "a.ts",
          text: "original content",
          version: "v1",
          lineEnding: "lf",
          hasBom: false,
          isSecret: false,
        },
      })
      .mockResolvedValueOnce({
        status: "ok",
        data: {
          path: "a.ts",
          text: "updated content",
          version: "v2",
          lineEnding: "lf",
          hasBom: false,
          isSecret: false,
        },
      });

    await useWorkspaceStore.getState().openFile("a.ts");
    useWorkspaceStore.getState().setDirty("a.ts", true);
    useWorkspaceStore.setState({
      conflict: { path: "a.ts", kind: "changedOnDisk" },
    });

    await useWorkspaceStore.getState().reload("a.ts");

    expect(useWorkspaceStore.getState().tabs[0]?.dirty).toBe(false);
    expect(useWorkspaceStore.getState().tabs[0]?.version).toBe("v2");
    expect(useWorkspaceStore.getState().conflict).toBeNull();
  });

  it("reject never writes", () => {
    useWorkspaceStore.setState({
      proposal: { path: "a.ts", original: "orig", proposed: "prop" },
    });

    useWorkspaceStore.getState().rejectProposal();

    expect(useWorkspaceStore.getState().proposal).toBeNull();
    expect(commands.writeFile).not.toHaveBeenCalled();
  });

  it("accept writes exactly the proposed text", async () => {
    vi.mocked(commands.writeFile).mockResolvedValueOnce({
      status: "ok",
      data: "v2",
    });

    useWorkspaceStore.setState({
      info: { name: "repo", path: "/repo", isGit: true },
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
      proposal: { path: "a.ts", original: "hello", proposed: "hello world" },
    });

    await useWorkspaceStore.getState().acceptProposal();

    expect(commands.writeFile).toHaveBeenCalledWith({
      path: "a.ts",
      text: "hello world",
      lineEnding: "lf",
      hasBom: false,
      expectedVersion: "v1",
    });

    expect(buffers.text("a.ts")).toBe("hello world");
    const tab = useWorkspaceStore.getState().tabs[0];
    expect(tab?.version).toBe("v2");
    expect(tab?.dirty).toBe(false);
    expect(useWorkspaceStore.getState().proposal).toBeNull();
  });

  it("asks once in a folder without git", async () => {
    vi.mocked(commands.writeFile).mockResolvedValue({
      status: "ok",
      data: "v2",
    });

    useWorkspaceStore.setState({
      info: { name: "no-git", path: "/no-git", isGit: false },
      gitWarned: false,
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
      proposal: { path: "a.ts", original: "hello", proposed: "hello world" },
    });

    await useWorkspaceStore.getState().acceptProposal();

    expect(commands.writeFile).not.toHaveBeenCalled();
    expect(useWorkspaceStore.getState().needsGitConfirm).toBe(true);

    await useWorkspaceStore.getState().confirmGit();

    expect(commands.writeFile).toHaveBeenCalledTimes(1);
    expect(useWorkspaceStore.getState().gitWarned).toBe(true);
    expect(useWorkspaceStore.getState().needsGitConfirm).toBe(false);

    useWorkspaceStore.setState({
      proposal: { path: "a.ts", original: "hello world", proposed: "done" },
    });

    await useWorkspaceStore.getState().acceptProposal();
    expect(commands.writeFile).toHaveBeenCalledTimes(2);
  });

  it("refuses to apply to a file with unsaved edits", async () => {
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
    });

    await useWorkspaceStore
      .getState()
      .propose({ path: "a.ts", selection: null }, "new code");

    expect(useWorkspaceStore.getState().proposal).toBeNull();
    expect(useWorkspaceStore.getState().error).toContain("a.ts");
  });

  it("a conflict at accept keeps the proposal", async () => {
    vi.mocked(commands.writeFile).mockResolvedValueOnce({
      status: "error",
      error: { kind: "changedOnDisk" },
    });

    useWorkspaceStore.setState({
      info: { name: "repo", path: "/repo", isGit: true },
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
      proposal: { path: "a.ts", original: "hello", proposed: "hello world" },
    });

    await useWorkspaceStore.getState().acceptProposal();

    expect(useWorkspaceStore.getState().proposal).toEqual({
      path: "a.ts",
      original: "hello",
      proposed: "hello world",
    });
    expect(useWorkspaceStore.getState().conflict).toEqual({
      path: "a.ts",
      kind: "changedOnDisk",
    });
  });

  it("reports unsaved state to Rust", async () => {
    vi.mocked(commands.writeFile).mockResolvedValueOnce({
      status: "ok",
      data: "v2",
    });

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
    });

    buffers.open("a.ts", createState("x", "a.ts"));
    useWorkspaceStore.getState().setDirty("a.ts", true);
    expect(commands.setUnsaved).toHaveBeenCalledWith(true);

    vi.mocked(commands.setUnsaved).mockClear();

    await useWorkspaceStore.getState().save("a.ts");
    expect(commands.setUnsaved).toHaveBeenCalledWith(false);
  });

  it("switching folders with unsaved tabs asks first", async () => {
    vi.mocked(commands.openFolder).mockResolvedValueOnce({
      status: "ok",
      data: null,
    });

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
    });

    await useWorkspaceStore.getState().openFolder();
    expect(commands.openFolder).not.toHaveBeenCalled();
    expect(useWorkspaceStore.getState().dirtyPrompt).toBe("open");

    await useWorkspaceStore.getState().discardAndProceed();
    expect(commands.openFolder).toHaveBeenCalled();
    expect(useWorkspaceStore.getState().dirtyPrompt).toBeNull();
  });

  it("keys a tab by the path that was asked for", async () => {
    vi.mocked(commands.readFile).mockResolvedValueOnce({
      status: "ok",
      data: {
        path: "src/a.ts",
        text: "x",
        version: "v1",
        lineEnding: "lf",
        hasBom: false,
        isSecret: false,
      },
    });

    await useWorkspaceStore.getState().openFile("inner/a.ts");

    expect(useWorkspaceStore.getState().tabs[0]?.path).toBe("inner/a.ts");
    expect(buffers.text("inner/a.ts")).toBe("x");
  });

  it("save never writes a tab whose text is missing", async () => {
    useWorkspaceStore.setState({ tabs: [tab("gone.ts", true)], active: "gone.ts" });
    buffers.remove("gone.ts");

    await useWorkspaceStore.getState().save("gone.ts");

    expect(commands.writeFile).not.toHaveBeenCalled();
    expect(useWorkspaceStore.getState().error).toMatch(/gone\.ts/);
  });

  it("saveAll reports whether everything was saved", async () => {
    buffers.open("a.ts", createState("x", "a.ts"));
    useWorkspaceStore.setState({ tabs: [tab("a.ts", true)] });

    vi.mocked(commands.writeFile).mockResolvedValueOnce({
      status: "error",
      error: { kind: "changedOnDisk" },
    });
    expect(await useWorkspaceStore.getState().saveAll()).toBe(false);

    vi.mocked(commands.writeFile).mockResolvedValueOnce({
      status: "ok",
      data: "v2",
    });
    expect(await useWorkspaceStore.getState().saveAll()).toBe(true);
  });

  it("opening another folder drops the old folder's buffers", async () => {
    buffers.open("a.ts", createState("old", "a.ts"));
    vi.mocked(commands.openFolder).mockResolvedValueOnce({
      status: "ok",
      data: { name: "b", path: "/b", isGit: true },
    });

    await useWorkspaceStore.getState().openFolder();

    expect(buffers.get("a.ts")).toBeUndefined();
  });

  it("a tool edit proposal never writes from the UI", async () => {
    useWorkspaceStore.getState().showToolProposal(42, "a.ts", "before", "after");

    expect(useWorkspaceStore.getState().proposal).toEqual({
      toolId: 42,
      path: "a.ts",
      original: "before",
      proposed: "after",
    });

    await useWorkspaceStore.getState().acceptProposal();

    expect(commands.answerTool).toHaveBeenCalledWith(42, true);
    expect(commands.writeFile).not.toHaveBeenCalled();
    expect(useWorkspaceStore.getState().proposal).toBeNull();

    // Now test reject
    useWorkspaceStore.getState().showToolProposal(43, "b.ts", "orig", "prop");
    useWorkspaceStore.getState().rejectProposal();

    expect(commands.answerTool).toHaveBeenCalledWith(43, false);
    expect(commands.writeFile).not.toHaveBeenCalled();
    expect(useWorkspaceStore.getState().proposal).toBeNull();
  });

  it("accepting a tool edit keeps the next proposal that arrives meanwhile", async () => {
    let answered: (v: boolean) => void = () => {};
    vi.mocked(commands.answerTool).mockReturnValueOnce(new Promise((r) => (answered = r)));
    useWorkspaceStore.getState().showToolProposal(1, "a.ts", "a", "b");

    const accepting = useWorkspaceStore.getState().acceptProposal();
    useWorkspaceStore.getState().showToolProposal(2, "a.ts", "b", "c");
    answered(true);
    await accepting;

    expect(useWorkspaceStore.getState().proposal?.toolId).toBe(2);
  });

  it("Accept pressed twice writes once", async () => {
    vi.mocked(commands.writeFile).mockResolvedValue({ status: "ok", data: "v2" });
    useWorkspaceStore.setState({
      info: { name: "repo", path: "/repo", isGit: true },
      tabs: [tab("a.ts", false)],
      proposal: { path: "a.ts", original: "hello", proposed: "hello world" },
    });

    await Promise.all([
      useWorkspaceStore.getState().acceptProposal(),
      useWorkspaceStore.getState().acceptProposal(),
    ]);

    expect(commands.writeFile).toHaveBeenCalledTimes(1);
  });

  it("text typed while a clean tab reloads is kept", async () => {
    vi.mocked(commands.readFile).mockResolvedValueOnce({
      status: "ok",
      data: { path: "a.ts", text: "one", version: "v1", lineEnding: "lf", hasBom: false, isSecret: false },
    });
    await useWorkspaceStore.getState().openFile("a.ts");
    let read: (v: unknown) => void = () => {};
    vi.mocked(commands.readFile).mockReturnValueOnce(new Promise((r) => (read = r)) as never);
    const revision = useWorkspaceStore.getState().revision;

    const reloading = useWorkspaceStore.getState().reloadIfClean("a.ts");
    buffers.set("a.ts", createState("typed", "a.ts"));
    useWorkspaceStore.getState().setDirty("a.ts", true);
    read({
      status: "ok",
      data: { path: "a.ts", text: "from agent", version: "v2", lineEnding: "lf", hasBom: false, isSecret: false },
    });
    await reloading;

    expect(buffers.text("a.ts")).toBe("typed");
    expect(useWorkspaceStore.getState().tabs[0]?.dirty).toBe(true);
    expect(useWorkspaceStore.getState().revision).toBe(revision);
  });

  it("asks once without git before a tool edit", async () => {
    useWorkspaceStore.setState({
      info: { name: "no-git", path: "/test", isGit: false },
      gitWarned: false,
    });

    useWorkspaceStore.getState().showToolProposal(99, "a.ts", "b", "a");

    await useWorkspaceStore.getState().acceptProposal();

    expect(useWorkspaceStore.getState().needsGitConfirm).toBe(true);
    expect(commands.answerTool).not.toHaveBeenCalled();

    await useWorkspaceStore.getState().confirmGit();

    expect(commands.answerTool).toHaveBeenCalledWith(99, true);
    expect(useWorkspaceStore.getState().needsGitConfirm).toBe(false);
    expect(useWorkspaceStore.getState().gitWarned).toBe(true);
  });

  it("Apply waits for a pending tool proposal", async () => {
    buffers.open("a.ts", createState("old", "a.ts"));
    useWorkspaceStore.setState({
      tabs: [tab("a.ts", false)],
    });

    useWorkspaceStore.getState().showToolProposal(77, "b.ts", "x", "y");

    await useWorkspaceStore
      .getState()
      .propose({ path: "a.ts", selection: null }, "new code");

    expect(useWorkspaceStore.getState().error).toBe("Answer the proposed change first.");
    expect(useWorkspaceStore.getState().proposal?.toolId).toBe(77);
  });

  it("switching folders stops the agent", async () => {
    vi.mocked(commands.openFolder).mockResolvedValueOnce({
      status: "ok",
      data: { name: "f", path: "/f", isGit: true },
    });

    await useWorkspaceStore.getState().forceOpenFolder();

    expect(commands.stopReply).toHaveBeenCalledWith("workspace");
  });

  it("a folder restores its own conversation", async () => {
    vi.mocked(commands.openFolder).mockResolvedValueOnce({
      status: "ok",
      data: { name: "my-project", path: "/path/to/my-project", isGit: true },
    });
    vi.mocked(commands.listConversations).mockResolvedValueOnce({
      status: "ok",
      data: [
        {
          id: 42,
          title: "Project chat",
          workspacePath: "/path/to/my-project",
          updatedAt: 500,
          pinned: false,
          archived: false,
        },
      ],
    });

    await useWorkspaceStore.getState().forceOpenFolder();

    expect(commands.listConversations).toHaveBeenCalledWith(
      "/path/to/my-project",
    );
    expect(useWorkspaceChatStore.getState().place).toBe("/path/to/my-project");
  });
});


describe("harness tabs", () => {
  const harnessIds = () => useWorkspaceStore.getState().harnesses.map((h) => h.id);

  beforeEach(() => {
    vi.clearAllMocks();
    useWorkspaceStore.setState({
      info: null,
      tabs: [],
      pendingHarness: null,
      harnesses: [],
      harnessTab: null,
      serverTab: null,
    });
  });

  it("waits for a folder, then starts once in a tab of its own", async () => {
    useWorkspaceStore.getState().launchHarness("claudeCode", "qwen3.5:2b");
    vi.mocked(commands.openFolder).mockResolvedValue({
      status: "ok",
      data: { name: "app", path: "/app", isGit: true },
    });
    await useWorkspaceStore.getState().forceOpenFolder();
    // Another folder's reset doesn't drop what is waiting for one.
    expect(useWorkspaceStore.getState().pendingHarness).toEqual({
      harness: "claudeCode",
      model: "qwen3.5:2b",
      connectionId: null,
      billedTo: null,
    });

    useWorkspaceStore.setState({ serverTab: 3 });
    useWorkspaceStore.getState().startPending();
    useWorkspaceStore.getState().startPending();
    const s = useWorkspaceStore.getState();
    expect(s.harnesses).toEqual([
      { id: expect.any(Number), harness: "claudeCode", model: "qwen3.5:2b", connectionId: null, billedTo: null },
    ]);
    expect(s.harnesses[0]!.id).toBeGreaterThan(0);
    expect(s.harnessTab).toBe(s.harnesses[0]!.id);
    expect(s.serverTab).toBeNull();
    expect(s.pendingHarness).toBeNull();
  });

  it("cancels what is waiting", () => {
    useWorkspaceStore.getState().launchHarness("codex", "m");
    useWorkspaceStore.getState().cancelHarness();
    useWorkspaceStore.getState().startPending();
    expect(harnessIds()).toEqual([]);
  });

  it("never selects a server tab and a harness tab together", () => {
    const { launchHarness, startPending, showHarness, setServerTab, showServer } =
      useWorkspaceStore.getState();
    launchHarness("codex", "m");
    startPending();
    const [id] = harnessIds();

    setServerTab(3);
    expect(useWorkspaceStore.getState().harnessTab).toBeNull();
    showHarness(id!);
    expect(useWorkspaceStore.getState().serverTab).toBeNull();
    showServer(4);
    expect(useWorkspaceStore.getState().harnessTab).toBeNull();
    expect(useWorkspaceStore.getState().serverTab).toBe(4);
  });

  it("closes one session, going back to the shell if it was showing", () => {
    const { launchHarness, startPending, showHarness, closeHarness } = useWorkspaceStore.getState();
    launchHarness("codex", "a");
    startPending();
    launchHarness("openCode", "b");
    startPending();
    const [first, second] = harnessIds();
    expect(second).not.toBe(first);

    showHarness(first!);
    closeHarness(second!);
    expect(useWorkspaceStore.getState().harnessTab).toBe(first);
    closeHarness(first!);
    expect(useWorkspaceStore.getState().harnessTab).toBeNull();
    expect(harnessIds()).toEqual([]);
  });

  it("drops the sessions when the folder closes", async () => {
    useWorkspaceStore.getState().launchHarness("codex", "m");
    useWorkspaceStore.getState().startPending();
    await useWorkspaceStore.getState().forceCloseFolder();
    expect(harnessIds()).toEqual([]);
    expect(useWorkspaceStore.getState().harnessTab).toBeNull();
  });
});

describe("a conflict is said where it can be seen", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    buffers.clear();
    useWorkspaceStore.setState({
      info: { name: "p", path: "/p", isGit: true },
      tabs: [],
      active: null,
      conflict: null,
      error: null,
      proposal: null,
      dirtyPrompt: null,
    });
  });

  const dirty = (path: string) => {
    buffers.set(path, createState("x", path));
    useWorkspaceStore.setState((s) => ({ tabs: [...s.tabs, tab(path, true)] }));
  };
  const refused = (kind: "changedOnDisk" | "notFound") =>
    ({ status: "error", error: { kind } }) as never;
  const ok = { status: "ok", data: "v2" } as const;

  it("Save all names the file, and a later good save doesn't wipe it", async () => {
    dirty("src/a.ts");
    dirty("b.ts");
    vi.mocked(commands.writeFile).mockResolvedValueOnce(refused("changedOnDisk")).mockResolvedValueOnce(ok);
    await useWorkspaceStore.getState().saveAll();
    expect(useWorkspaceStore.getState().error).toBe("a.ts changed on disk.");

    // Solved: Overwrite.
    vi.mocked(commands.writeFile).mockResolvedValueOnce(ok);
    await useWorkspaceStore.getState().save("src/a.ts", { overwrite: true });
    expect(useWorkspaceStore.getState().error).toBeNull();
    expect(useWorkspaceStore.getState().conflict).toBeNull();
  });

  it("Accept names a deleted file, and closing its tab clears it", async () => {
    dirty("a.ts");
    useWorkspaceStore.setState({ proposal: { path: "a.ts", original: "x", proposed: "y" } });
    vi.mocked(commands.writeFile).mockResolvedValueOnce(refused("notFound"));
    await useWorkspaceStore.getState().acceptProposal();
    expect(useWorkspaceStore.getState().error).toBe("a.ts was deleted or moved.");

    useWorkspaceStore.getState().closeTab("a.ts");
    expect(useWorkspaceStore.getState().error).toBeNull();
  });
});
