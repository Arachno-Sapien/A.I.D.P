import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    sendMessage: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    runAgent: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    answerTool: vi.fn().mockResolvedValue(true),
    stopReply: vi.fn(),
    listConversations: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    createConversation: vi.fn().mockResolvedValue({
      status: "ok",
      data: { id: 1, title: "test", workspacePath: null, updatedAt: 100, pinned: false, archived: false },
    }),
    deleteConversation: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    loadMessages: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    appendMessage: vi.fn().mockResolvedValue({ status: "ok", data: 1 }),
    setConversationPinned: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    setConversationArchived: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    pickAttachments: vi.fn(),
    attachBytes: vi.fn(),
    discardAttachment: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    listConnections: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    chatModels: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    setDefaultModel: vi.fn().mockResolvedValue({ status: "ok", data: null }),
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage = (_: unknown) => {};
  },
}));

import { commands } from "../../lib/bindings";
import { useModelsStore } from "../models/store";
import { createChatStore, useChatStore, type UiMessage } from "./store";
import { fromStored } from "./persist";

describe("useChatStore", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useChatStore.setState({
      messages: [],
      streaming: false,
      conversationId: null,
      place: null,
      conversations: [],
      saveError: null,
    });
  });

  it("appends delta text", () => {
    useChatStore.setState({
      messages: [
        { id: "1", role: "assistant", text: "", status: "streaming" },
      ],
      streaming: true,
    });

    useChatStore.getState().applyEvent("1", { event: "delta", data: "Hel" });
    useChatStore.getState().applyEvent("1", { event: "delta", data: "lo" });

    const msgs = useChatStore.getState().messages;
    expect(msgs[0]?.text).toBe("Hello");
  });

  it("marks done replies complete", () => {
    useChatStore.setState({
      messages: [
        { id: "1", role: "assistant", text: "Hello", status: "streaming" },
      ],
      streaming: true,
    });

    useChatStore.getState().applyEvent("1", {
      event: "done",
      data: { tokensIn: 5, tokensOut: 2 },
    });

    const state = useChatStore.getState();
    expect(state.messages[0]?.status).toBe("complete");
    expect(state.streaming).toBe(false);
  });

  it("a reply whose effort was ignored says so", () => {
    useChatStore.setState({
      conversationId: 7,
      messages: [{ id: "1", role: "assistant", text: "Hi", status: "streaming" }],
      streaming: true,
    });
    useChatStore.getState().applyEvent("1", {
      event: "done",
      data: { tokensIn: 1, tokensOut: 1, effortIgnored: true },
    });
    expect(useChatStore.getState().messages[0]?.effortIgnored).toBe(true);
    const saved = vi.mocked(commands.appendMessage).mock.lastCall?.[1];
    expect(JSON.parse(saved!.contentParts).effortIgnored).toBe(true);
  });

  it("a reply cut off by its length limit stays a finished reply and says so", () => {
    useChatStore.setState({
      conversationId: 7,
      messages: [{ id: "1", role: "assistant", text: "Half", status: "streaming" }],
      streaming: true,
    });
    useChatStore.getState().applyEvent("1", {
      event: "done",
      data: { tokensIn: 1, tokensOut: 1, cutOff: true },
    });
    // Only finished and stopped replies go along with the next message.
    expect(useChatStore.getState().messages[0]).toMatchObject({ status: "complete", cutOff: true });
    const saved = vi.mocked(commands.appendMessage).mock.lastCall?.[1];
    expect(fromStored(saved!.contentParts).cutOff).toBe(true);
  });

  it("refreshes the models when a reply says its effort was ignored", () => {
    const original = useModelsStore.getState().refresh;
    const refresh = vi.fn().mockResolvedValue(undefined);
    useModelsStore.setState({ refresh });
    useChatStore.setState({
      conversationId: 7,
      messages: [{ id: "1", role: "assistant", text: "Hi", status: "streaming" }],
      streaming: true,
    });
    useChatStore.getState().applyEvent("1", {
      event: "done",
      data: { tokensIn: 1, tokensOut: 1, effortIgnored: true },
    });
    expect(refresh).toHaveBeenCalledTimes(1);
    useModelsStore.setState({ refresh: original });
  });

  it("marks cancelled replies stopped", () => {
    useChatStore.setState({
      messages: [
        { id: "1", role: "assistant", text: "Part", status: "streaming" },
      ],
      streaming: true,
    });

    useChatStore.getState().applyEvent("1", {
      event: "error",
      data: { kind: "cancelled" },
    });

    const state = useChatStore.getState();
    expect(state.messages[0]?.status).toBe("stopped");
    expect(state.streaming).toBe(false);
  });

  it("marks failed replies error and keeps the kind", () => {
    useChatStore.setState({
      messages: [
        { id: "1", role: "assistant", text: "", status: "streaming" },
      ],
      streaming: true,
    });

    useChatStore.getState().applyEvent("1", {
      event: "error",
      data: { kind: "offline" },
    });

    const state = useChatStore.getState();
    expect(state.messages[0]?.status).toBe("error");
    expect(state.messages[0]?.error).toEqual({ kind: "offline" });
    expect(state.streaming).toBe(false);
  });

  it("ignores send while a reply is streaming", async () => {
    useChatStore.setState({ streaming: true });
    await useChatStore.getState().send("x", { connectionId: 1, modelId: "m1" });
    expect(commands.sendMessage).not.toHaveBeenCalled();
  });

  it("sends history without failed replies", async () => {
    useChatStore.setState({
      messages: [
        { id: "m1", role: "user", text: "a", status: "complete" },
        {
          id: "m2",
          role: "assistant",
          text: "b",
          status: "error",
          error: { kind: "offline" },
        },
        { id: "m3", role: "user", text: "c", status: "complete" },
        { id: "m4", role: "assistant", text: "partial", status: "stopped" },
      ],
      streaming: false,
    });

    await useChatStore.getState().send("d", { connectionId: 1, modelId: "m1" });

    expect(commands.sendMessage).toHaveBeenCalledWith(
      "chat",
      1,
      "m1",
      [
        { role: "user", content: "a" },
        { role: "user", content: "c" },
        { role: "assistant", content: "partial" },
        { role: "user", content: "d" },
      ],
      expect.anything(),
    );
  });

  it("leaves empty replies out of the history", async () => {
    useChatStore.setState({
      messages: [
        { id: "m1", role: "user", text: "a", status: "complete" },
        { id: "m2", role: "assistant", text: "", status: "stopped" },
      ],
      streaming: false,
    });

    await useChatStore.getState().send("b", { connectionId: 1, modelId: "m1" });

    expect(commands.sendMessage).toHaveBeenCalledWith(
      "chat",
      1,
      "m1",
      [
        { role: "user", content: "a" },
        { role: "user", content: "b" },
      ],
      expect.anything(),
    );
  });

  it("shows a command error on the reply", async () => {
    vi.mocked(commands.sendMessage).mockResolvedValueOnce({
      status: "error",
      error: { kind: "keyMissing" },
    });

    await useChatStore.getState().send("hi", { connectionId: 1, modelId: "m1" });

    const state = useChatStore.getState();
    expect(state.streaming).toBe(false);
    expect(state.messages.length).toBe(2);
    const assistant = state.messages[1];
    expect(assistant.role).toBe("assistant");
    expect(assistant.status).toBe("error");
    expect(assistant.commandError).toEqual({ kind: "keyMissing" });
  });

  it("sends content and a system message, shows the text", async () => {
    await useChatStore
      .getState()
      .send(
        "q",
        { connectionId: 1, modelId: "m1" },
        { content: "FULL", system: "SYS", chips: ["a.ts"] },
      );

    expect(commands.sendMessage).toHaveBeenCalledWith(
      "chat",
      1,
      "m1",
      [
        { role: "system", content: "SYS" },
        { role: "user", content: "FULL" },
      ],
      expect.anything(),
    );

    const msgs = useChatStore.getState().messages;
    expect(msgs[0]?.role).toBe("user");
    expect(msgs[0]?.text).toBe("q");
    expect(msgs[0]?.chips).toEqual(["a.ts"]);
    expect(msgs[0]?.content).toBe("FULL");
  });

  it("two stores stream independently", async () => {
    const useWsChatStore = createChatStore("workspace");
    useChatStore.setState({ streaming: true });

    expect(useWsChatStore.getState().streaming).toBe(false);

    await useWsChatStore.getState().stop();
    expect(commands.stopReply).toHaveBeenCalledWith("workspace");
  });

  it("agent send calls runAgent", async () => {
    await useChatStore.getState().send(
      "agent task",
      { connectionId: 1, modelId: "m1" },
      { agent: true, system: "SHOULD NOT BE ADDED" },
    );

    expect(commands.runAgent).toHaveBeenCalledWith(
      "chat",
      1,
      "m1",
      [{ role: "user", content: "agent task" }],
      { reviewAtEnd: false, runCommands: false, hyper: false },
      expect.anything(),
    );
    expect(commands.sendMessage).not.toHaveBeenCalled();

    const state = useChatStore.getState();
    const assistant = state.messages[1];
    expect(assistant.parts).toEqual([]);
  });

  it("tool events build parts in order", () => {
    useChatStore.setState({
      messages: [
        {
          id: "1",
          role: "assistant",
          text: "",
          parts: [],
          status: "streaming",
        },
      ],
      streaming: true,
    });

    useChatStore.getState().applyEvent("1", { event: "delta", data: "First text. " });
    useChatStore.getState().applyEvent("1", {
      event: "toolCall",
      data: {
        id: 42,
        action: { tool: "readFile", path: "src/main.rs" },
        needsAnswer: false,
      },
    });
    useChatStore.getState().applyEvent("1", {
      event: "toolResult",
      data: {
        id: 42,
        outcome: { status: "ok", summary: "read 10 lines" },
      },
    });
    useChatStore.getState().applyEvent("1", { event: "delta", data: "Second text." });

    const msg = useChatStore.getState().messages[0];
    expect(msg.text).toBe("First text. Second text.");
    expect(msg.parts).toEqual([
      { kind: "text", text: "First text. " },
      {
        kind: "step",
        step: {
          id: 42,
          action: { tool: "readFile", path: "src/main.rs" },
          needsAnswer: false,
          outcome: { status: "ok", summary: "read 10 lines" },
        },
      },
      { kind: "text", text: "Second text." },
    ]);
  });

  it("unfinished steps end stopped", () => {
    useChatStore.setState({
      messages: [
        {
          id: "1",
          role: "assistant",
          text: "",
          parts: [],
          status: "streaming",
        },
      ],
      streaming: true,
    });

    useChatStore.getState().applyEvent("1", {
      event: "toolCall",
      data: {
        id: 10,
        action: { tool: "runCommand", command: "del x", folder: "C:\\test" },
        needsAnswer: true,
      },
    });

    useChatStore.getState().applyEvent("1", {
      event: "error",
      data: { kind: "cancelled" },
    });

    const msg = useChatStore.getState().messages[0];
    expect(msg.status).toBe("stopped");
    expect(msg.parts).toEqual([
      {
        kind: "step",
        step: {
          id: 10,
          action: { tool: "runCommand", command: "del x", folder: "C:\\test" },
          needsAnswer: true,
          outcome: { status: "stopped" },
        },
      },
    ]);
  });

  it("answer marks the step and calls answerTool", async () => {
    useChatStore.setState({
      messages: [
        {
          id: "1",
          role: "assistant",
          text: "",
          parts: [
            {
              kind: "step",
              step: {
                id: 3,
                action: { tool: "runCommand", command: "npm test", folder: "C:\\test" },
                needsAnswer: true,
              },
            },
          ],
          status: "streaming",
        },
      ],
      streaming: true,
    });

    await useChatStore.getState().answer(3, true);

    expect(commands.answerTool).toHaveBeenCalledWith(3, true);
    const step = (useChatStore.getState().messages[0].parts?.[0] as any)?.step;
    expect(step.answered).toBe(true);
  });

  it("saves the user message then the reply", async () => {
    vi.mocked(commands.createConversation).mockResolvedValueOnce({
      status: "ok",
      data: { id: 123, title: "hello", workspacePath: null, updatedAt: 1000, pinned: false, archived: false },
    });
    vi.mocked(commands.appendMessage).mockResolvedValue({
      status: "ok",
      data: 1,
    });

    useModelsStore.setState({
      chatModels: [
        {
          connectionId: 1,
          modelId: "m1",
          displayName: "Model One",
          connectionLabel: "Provider",
          isDefault: true,
          supportsTools: true,
          isLocal: false,
          contextTokens: null,
        },
      ],
    });

    await useChatStore
      .getState()
      .send("hello", { connectionId: 1, modelId: "m1" });

    expect(commands.createConversation).toHaveBeenCalledWith("hello", null);
    expect(useChatStore.getState().conversationId).toBe(123);

    expect(commands.appendMessage).toHaveBeenCalledWith(
      123,
      expect.objectContaining({
        role: "user",
        status: "complete",
      }),
    );

    const assistantId = useChatStore.getState().messages[1].id;
    useChatStore.getState().applyEvent(assistantId, {
      event: "done",
      data: { tokensIn: 10, tokensOut: 20 },
    });

    expect(commands.appendMessage).toHaveBeenCalledWith(
      123,
      expect.objectContaining({
        role: "assistant",
        status: "complete",
        modelName: "Model One",
        tokensIn: 10,
        tokensOut: 20,
      }),
    );
  });

  it("saves stopped and failed replies with their status", async () => {
    useChatStore.setState({ conversationId: 123 });
    vi.mocked(commands.appendMessage).mockResolvedValue({
      status: "ok",
      data: 2,
    });

    useChatStore.setState({
      messages: [
        {
          id: "a1",
          role: "assistant",
          text: "part",
          status: "streaming",
          modelName: "Model One",
        },
      ],
    });
    useChatStore.getState().applyEvent("a1", {
      event: "error",
      data: { kind: "cancelled" },
    });
    expect(commands.appendMessage).toHaveBeenCalledWith(
      123,
      expect.objectContaining({
        role: "assistant",
        status: "stopped",
        errorKind: null,
      }),
    );

    useChatStore.setState({
      messages: [
        {
          id: "a2",
          role: "assistant",
          text: "",
          status: "streaming",
          modelName: "Model One",
        },
      ],
    });
    useChatStore.getState().applyEvent("a2", {
      event: "error",
      data: { kind: "offline" },
    });
    expect(commands.appendMessage).toHaveBeenCalledWith(
      123,
      expect.objectContaining({
        role: "assistant",
        status: "error",
        errorKind: "offline",
      }),
    );
  });

  it("saves a partial reply after the folder changes", async () => {
    useChatStore.setState({
      conversationId: 7,
      place: "/folder-a",
      conversations: [
        { id: 7, title: "Chat 7", workspacePath: "/folder-a", updatedAt: 100, pinned: false, archived: false },
      ],
    });
    vi.mocked(commands.appendMessage).mockResolvedValue({
      status: "ok",
      data: 1,
    });
    vi.mocked(commands.loadMessages).mockResolvedValue({
      status: "ok",
      data: [],
    });

    await useChatStore.getState().send("hello", { connectionId: 1, modelId: "m1" });
    const channel = vi.mocked(commands.sendMessage).mock.calls[0][4] as any;

    channel.onmessage({ event: "delta", data: "Hel" });

    // User switches folder / loads conversation 9
    await useChatStore.getState().load(9);
    expect(useChatStore.getState().conversationId).toBe(9);

    // Cancelled error arrives for conversation 7's stream
    channel.onmessage({
      event: "error",
      data: { kind: "cancelled" },
    });

    // appendMessage(7, { status: "stopped", ... "Hel" ... })
    expect(commands.appendMessage).toHaveBeenCalledWith(
      7,
      expect.objectContaining({
        role: "assistant",
        status: "stopped",
        contentParts: expect.stringContaining("Hel"),
      }),
    );
    // Nothing is appended to 9
    const callsTo9 = vi
      .mocked(commands.appendMessage)
      .mock.calls.filter((call) => call[0] === 9);
    expect(callsTo9.length).toBe(0);
  });

  it("opens the newest chat and restores model names", async () => {
    vi.mocked(commands.listConversations).mockResolvedValueOnce({
      status: "ok",
      data: [
        { id: 10, title: "Chat Ten", workspacePath: null, updatedAt: 200, pinned: false, archived: false },
        { id: 9, title: "Chat Nine", workspacePath: null, updatedAt: 100, pinned: false, archived: false },
      ],
    });
    vi.mocked(commands.loadMessages).mockResolvedValueOnce({
      status: "ok",
      data: [
        {
          id: 1,
          role: "assistant",
          contentParts: JSON.stringify({ v: 1, text: "hi" }),
          modelRef: "1:m1",
          modelName: "Model One",
          status: "complete",
          errorKind: null,
          tokensIn: null,
          tokensOut: null,
          createdAt: 100,
        },
      ],
    });

    await useChatStore.getState().openPlace(null);

    expect(commands.listConversations).toHaveBeenCalledWith(null);
    expect(commands.loadMessages).toHaveBeenCalledWith(10);
    expect(useChatStore.getState().conversationId).toBe(10);
    expect(useChatStore.getState().messages[0].modelName).toBe("Model One");
  });

  it("openPlace opens the newest unarchived chat", async () => {
    vi.mocked(commands.listConversations).mockResolvedValueOnce({
      status: "ok",
      data: [
        { id: 3, title: "Chat Three", workspacePath: null, updatedAt: 300, pinned: false, archived: true },
        { id: 2, title: "Chat Two", workspacePath: null, updatedAt: 200, pinned: false, archived: false },
        { id: 1, title: "Chat One", workspacePath: null, updatedAt: 100, pinned: false, archived: false },
      ],
    });

    await useChatStore.getState().openPlace(null);

    expect(commands.loadMessages).toHaveBeenCalledWith(2);
    expect(useChatStore.getState().conversationId).toBe(2);
  });

  it("archiving the open chat opens the next one", async () => {
    useChatStore.setState({
      conversationId: 2,
      conversations: [
        { id: 2, title: "Chat Two", workspacePath: null, updatedAt: 200, pinned: false, archived: false },
        { id: 1, title: "Chat One", workspacePath: null, updatedAt: 100, pinned: false, archived: false },
      ],
    });

    await useChatStore.getState().setArchived(2, true);

    expect(commands.setConversationArchived).toHaveBeenCalledWith(2, true);
    expect(useChatStore.getState().conversationId).toBe(1);

    // Archiving the last remaining opens startNew
    await useChatStore.getState().setArchived(1, true);
    expect(useChatStore.getState().conversationId).toBeNull();
  });

  it("pinning keeps the open chat", async () => {
    useChatStore.setState({
      conversationId: 1,
      conversations: [
        { id: 1, title: "Chat One", workspacePath: null, updatedAt: 100, pinned: false, archived: false },
      ],
    });

    await useChatStore.getState().setPinned(1, true);

    expect(commands.setConversationPinned).toHaveBeenCalledWith(1, true);
    expect(useChatStore.getState().conversationId).toBe(1);
    expect(useChatStore.getState().conversations[0].pinned).toBe(true);
  });

  it("a failed pin or archive leaves the list and the open chat as they were", async () => {
    const before = [
      { id: 1, title: "Chat One", workspacePath: null, updatedAt: 100, pinned: false, archived: false },
      { id: 2, title: "Chat Two", workspacePath: null, updatedAt: 90, pinned: false, archived: false },
    ];
    useChatStore.setState({ conversationId: 1, conversations: before });
    vi.mocked(commands.setConversationPinned).mockResolvedValueOnce({
      status: "error",
      error: { kind: "notFound" },
    });
    vi.mocked(commands.setConversationArchived).mockResolvedValueOnce({
      status: "error",
      error: { kind: "notFound" },
    });

    await useChatStore.getState().setPinned(1, true);
    await useChatStore.getState().setArchived(1, true);

    expect(useChatStore.getState().conversations).toEqual(before);
    expect(useChatStore.getState().conversationId).toBe(1);
    expect(commands.loadMessages).not.toHaveBeenCalled();
  });

  it("sending in an archived chat un-archives it in the list", async () => {
    useChatStore.setState({
      conversationId: 1,
      conversations: [
        { id: 1, title: "Archived Chat", workspacePath: null, updatedAt: 100, pinned: false, archived: true },
      ],
    });
    useModelsStore.setState({
      chatModels: [
        {
          connectionId: 1,
          connectionLabel: "OpenRouter",
          modelId: "m1",
          displayName: "Model 1",
          isDefault: true,
          supportsTools: null,
          isLocal: false,
          contextTokens: null,
        },
      ],
    });

    await useChatStore.getState().send("hello again", { connectionId: 1, modelId: "m1" });

    expect(useChatStore.getState().conversations[0].archived).toBe(false);
  });

  it("a failed delete leaves the list and the open chat as they were", async () => {
    const chat = { id: 3, title: "kept", workspacePath: null, updatedAt: 1, pinned: false, archived: false };
    vi.mocked(commands.deleteConversation).mockResolvedValueOnce({
      status: "error",
      error: { kind: "storage", message: "disk full" },
    } as never);
    useChatStore.setState({ conversations: [chat], conversationId: 3 });

    await useChatStore.getState().remove(3);

    expect(useChatStore.getState().conversations).toEqual([chat]);
    expect(useChatStore.getState().conversationId).toBe(3);
  });

  it("Send pressed twice at once sends one message", async () => {
    const model = { connectionId: 1, modelId: "m" };
    const first = useChatStore.getState().send("hello", model);
    const second = useChatStore.getState().send("hello", model);
    await Promise.all([first, second]);

    expect(commands.sendMessage).toHaveBeenCalledTimes(1);
    expect(useChatStore.getState().messages.filter((m) => m.role === "user")).toHaveLength(1);
  });

  it("remove skips archived chats when choosing the next one", async () => {
    useChatStore.setState({
      conversationId: 3,
      conversations: [
        { id: 3, title: "Chat Three", workspacePath: null, updatedAt: 300, pinned: false, archived: false },
        { id: 2, title: "Chat Two", workspacePath: null, updatedAt: 200, pinned: false, archived: true },
        { id: 1, title: "Chat One", workspacePath: null, updatedAt: 100, pinned: false, archived: false },
      ],
      place: null,
    });

    await useChatStore.getState().remove(3);

    expect(commands.deleteConversation).toHaveBeenCalledWith(3);
    expect(useChatStore.getState().conversationId).toBe(1);
  });

  it("Send locks the chat before saving, and history comes from the chat it was sent in", async () => {
    const store = createChatStore("chat");
    store.setState({
      messages: [{ id: "a1", role: "user", text: "from A", status: "complete" }],
    });
    let finishCreate: (v: unknown) => void = () => {};
    vi.mocked(commands.createConversation).mockReturnValueOnce(
      new Promise((r) => (finishCreate = r)) as never,
    );
    vi.mocked(commands.loadMessages).mockResolvedValueOnce({
      status: "ok",
      data: [
        {
          id: 1, role: "user", contentParts: JSON.stringify({ v: 1, text: "from B" }),
          modelRef: null, modelName: null, status: "complete", errorKind: null,
          tokensIn: null, tokensOut: null, createdAt: 1,
        },
      ],
    });
    const notes = { id: "c".repeat(64), name: "late.md", mime: "text/plain", size: 1, kind: "text" as const, warning: null };

    const sent = store.getState().send("hi", { connectionId: 1, modelId: "m" });
    // Stop shows and switching is blocked while the message is saved.
    expect(store.getState().streaming).toBe(true);
    // A file pasted in this window is kept for the next message.
    store.getState().addAttachments([notes]);
    // Another chat opened in this window is not sent as context.
    await store.getState().load(9);
    finishCreate({
      status: "ok",
      data: { id: 1, title: "hi", workspacePath: null, updatedAt: 1, pinned: false, archived: false },
    });
    await sent;

    const history = vi.mocked(commands.sendMessage).mock.calls[0][3];
    expect(history.map((h) => h.content)).toEqual(["from A", "hi"]);
    expect(store.getState().pending.map((p) => p.id)).toEqual([notes.id]);
    expect(store.getState().messages.map((m) => m.text)).toEqual(["from B"]);
  });

  it("a late end of an old reply leaves the newer reply streaming", async () => {
    const store = createChatStore("workspace");
    const model = { connectionId: 1, modelId: "m" };
    await store.getState().send("one", model);
    const first = vi.mocked(commands.sendMessage).mock.calls[0][4] as any;
    await store.getState().load(9);
    await store.getState().send("two", model);
    const second = vi.mocked(commands.sendMessage).mock.calls[1][4] as any;

    first.onmessage({ event: "error", data: { kind: "cancelled" } });
    expect(store.getState().streaming).toBe(true);
    second.onmessage({ event: "done", data: { tokensIn: 1, tokensOut: 1 } });
    expect(store.getState().streaming).toBe(false);
  });
});

describe("attachments", () => {
  const png = { id: "a".repeat(64), name: "shot.png", mime: "image/png", size: 2048, kind: "image" as const, warning: null };
  const notes = { id: "b".repeat(64), name: "notes.md", mime: "text/plain", size: 5, kind: "text" as const, warning: null };
  const model = { connectionId: 1, modelId: "m" };
  const chatModel = (supportsVision?: boolean) => ({
    connectionId: 1, connectionLabel: "Local", modelId: "m", displayName: "M", isDefault: true,
    supportsTools: null, supportsVision, isLocal: true, contextTokens: null,
  });

  beforeEach(() => {
    vi.clearAllMocks();
    useChatStore.setState({ messages: [], streaming: false, conversationId: null, conversations: [], pending: [], attachNotice: null });
    useModelsStore.setState({ chatModels: [chatModel()] });
  });

  it("keeps at most five and says why", () => {
    const six = Array.from({ length: 6 }, (_, i) => ({ ...notes, id: String(i).repeat(64), name: `f${i}.md` }));
    useChatStore.getState().addAttachments(six);
    expect(useChatStore.getState().pending).toHaveLength(5);
    expect(useChatStore.getState().attachNotice).toContain("5");
  });

  it("the same file twice is kept once", () => {
    useChatStore.getState().addAttachments([notes]);
    useChatStore.getState().addAttachments([notes]);
    expect(useChatStore.getState().pending).toHaveLength(1);
  });

  it("the paperclip adds what Rust returns and reports what it refused", async () => {
    vi.mocked(commands.pickAttachments).mockResolvedValue({
      status: "ok",
      data: { added: [png], refused: ["tool.bin isn't an image, a PDF or a text file"] },
    });
    await useChatStore.getState().pickAttachments();
    expect(useChatStore.getState().pending.map((a) => a.name)).toEqual(["shot.png"]);
    expect(useChatStore.getState().attachNotice).toContain("tool.bin");
  });

  it("a pasted file is sent to Rust as base64", async () => {
    vi.mocked(commands.attachBytes).mockResolvedValue({ status: "ok", data: png });
    const file = new File([new Uint8Array([137, 80, 78, 71])], "shot.png", { type: "image/png" });
    await useChatStore.getState().pasteFiles([file]);
    expect(commands.attachBytes).toHaveBeenCalledWith("shot.png", "iVBORw==");
    expect(useChatStore.getState().pending.map((a) => a.id)).toEqual([png.id]);
  });

  it("a pasted file too large, or one that can't be read, is refused and the rest still added", async () => {
    vi.mocked(commands.attachBytes).mockResolvedValue({ status: "ok", data: png });
    const huge = new File(["x"], "huge.iso");
    Object.defineProperty(huge, "size", { value: 21 * 1024 * 1024 });
    const huge_read = vi.spyOn(huge, "arrayBuffer");
    // A pasted folder comes as a File whose bytes can't be read.
    const folder = new File([], "folder");
    folder.arrayBuffer = () => Promise.reject(new Error("not readable"));
    const shot = new File([new Uint8Array([137, 80, 78, 71])], "shot.png");

    await useChatStore.getState().pasteFiles([huge, folder, shot]);
    expect(huge_read).not.toHaveBeenCalled();
    expect(commands.attachBytes).toHaveBeenCalledTimes(1);
    expect(useChatStore.getState().pending.map((a) => a.id)).toEqual([png.id]);
    const notice = useChatStore.getState().attachNotice ?? "";
    expect(notice).toContain("huge.iso");
    expect(notice).toContain("folder");
  });

  it("a file taken out of the composer is thrown away unless another chat still holds it", () => {
    const side = createChatStore("workspace");
    useChatStore.getState().addAttachments([notes]);
    side.getState().addAttachments([notes]);
    useChatStore.getState().removeAttachment(notes.id);
    expect(commands.discardAttachment).not.toHaveBeenCalled();
    side.getState().removeAttachment(notes.id);
    expect(commands.discardAttachment).toHaveBeenCalledWith(notes.id);
  });

  it("Send carries the attachments and clears them", async () => {
    useChatStore.getState().addAttachments([notes, png]);
    await useChatStore.getState().send("look", model);
    const history = vi.mocked(commands.sendMessage).mock.calls[0][3];
    expect(history[history.length - 1]).toEqual({
      role: "user",
      content: "look",
      attachments: [{ id: notes.id, name: "notes.md" }, { id: png.id, name: "shot.png" }],
    });
    expect(useChatStore.getState().pending).toEqual([]);
    const sent = useChatStore.getState().messages.find((m) => m.role === "user");
    expect(sent?.attachments?.map((a) => a.name)).toEqual(["notes.md", "shot.png"]);
  });

  it("a message with only an attachment is sent, titled by the file", async () => {
    useChatStore.getState().addAttachments([notes]);
    await useChatStore.getState().send("", model);
    expect(commands.createConversation).toHaveBeenCalledWith("notes.md", null);
    expect(commands.sendMessage).toHaveBeenCalled();
  });

  it("earlier messages keep their attachments in the history", async () => {
    useChatStore.setState({
      messages: [{ id: "u1", role: "user", text: "first", status: "complete", attachments: [notes] }],
    });
    await useChatStore.getState().send("again", model);
    const history = vi.mocked(commands.sendMessage).mock.calls[0][3];
    expect(history[0]).toEqual({ role: "user", content: "first", attachments: [{ id: notes.id, name: "notes.md" }] });
  });

  it("an image is not sent to a model that can't see", async () => {
    useModelsStore.setState({ chatModels: [chatModel(false)] });
    useChatStore.getState().addAttachments([png]);
    await useChatStore.getState().send("look", model);
    expect(commands.sendMessage).not.toHaveBeenCalled();
    expect(useChatStore.getState().attachNotice).toBe("This model can't read images");
    expect(useChatStore.getState().pending).toHaveLength(1);
  });

  describe("retry with another model", () => {
    const models = [
      { connectionId: 1, connectionLabel: "A", modelId: "m1", displayName: "Model One", isLocal: false, supportsTools: true, contextTokens: null },
      { connectionId: 2, connectionLabel: "B", modelId: "m2", displayName: "Model Two", isLocal: false, supportsTools: true, contextTokens: null },
      { connectionId: 3, connectionLabel: "C", modelId: "m3", displayName: "No Tools", isLocal: false, supportsTools: false, contextTokens: null },
    ];
    const failedTask: UiMessage[] = [
      { id: "u0", role: "user", text: "Hi", status: "complete" },
      { id: "a0", role: "assistant", text: "Hello!", status: "complete" },
      { id: "u1", role: "user", text: "Build it", content: "[file] Build it", status: "complete" },
      {
        id: "a1",
        role: "assistant",
        text: "Starting.",
        status: "error",
        modelRef: "1:m1",
        modelName: "Model One",
        error: { kind: "rateLimited", retryAfterSecs: null },
        request: { agent: true, reviewAtEnd: true },
        parts: [
          { kind: "text", text: "Starting." },
          { kind: "step", step: { id: 1, action: { tool: "runCommand", command: "npm test", folder: "C:/p" }, needsAnswer: false, outcome: { status: "command", exitCode: 0, output: "", timedOut: false } } },
        ],
      },
    ];

    beforeEach(() => {
      useModelsStore.setState({ chatModels: models as never, selected: { connectionId: 1, modelId: "m1" } });
      useChatStore.setState({ messages: failedTask, streaming: false, conversationId: 5, hyper: false });
    });

    it("carries the task on with the chosen model, with what the first one did", async () => {
      const note = await useChatStore.getState().retry("a1", { connectionId: 2, modelId: "m2" });
      expect(note).toBeNull();

      const [surface, conn, model, history, options] = vi.mocked(commands.runAgent).mock.calls[0];
      expect([surface, conn, model]).toEqual(["chat", 2, "m2"]);
      expect(options).toEqual({ reviewAtEnd: true, runCommands: false, hyper: false });
      expect(history.map((h) => h.role)).toEqual(["user", "assistant", "user", "assistant", "user"]);
      expect(history[2].content).toBe("[file] Build it");
      expect(history[3].content).toContain("Model One started on this and stopped with an error: The provider is rate limiting you");
      expect(history[3].content).toContain("- Ran `npm test` (exit code 0)");
      expect(history[4].content).toMatch(/^Carry on from where that stopped/);

      // The failed reply stays; the new one comes after it, and the picker follows.
      const msgs = useChatStore.getState().messages;
      expect(msgs.map((m) => m.id).slice(0, 4)).toEqual(["u0", "a0", "u1", "a1"]);
      expect(msgs[4]).toMatchObject({ role: "assistant", modelName: "Model Two", parts: [], request: { agent: true, reviewAtEnd: true } });
      expect(useModelsStore.getState().selected).toEqual({ connectionId: 2, modelId: "m2" });
      expect(commands.setDefaultModel).toHaveBeenCalledWith(2, "m2");
    });

    /** The task above, ended by the step limit instead of an error. */
    const outOfSteps = (...after: UiMessage[]): UiMessage[] => [
      ...failedTask.slice(0, 3),
      { ...failedTask[3], error: { kind: "stepLimit", steps: 25 } },
      ...after,
    ];

    it("a message after the step limit carries on from what the run did", async () => {
      useChatStore.setState({ messages: outOfSteps() });
      await useChatStore.getState().send("go on", { connectionId: 1, modelId: "m1" }, { agent: true });

      const history = vi.mocked(commands.runAgent).mock.calls[0][3];
      expect(history.map((h) => h.role)).toEqual(["user", "assistant", "user", "assistant", "user"]);
      expect(history[3].content).toContain("Model One started on this and used up its 25 steps for one message.");
      expect(history[3].content).toContain("- Ran `npm test` (exit code 0)");
      expect(history[3].content).toContain("What it wrote:\nStarting.");
      expect(history[4].content).toBe("go on");
    });

    it("a reply that took over after the step limit is sent as one turn with it", async () => {
      const tookOver: UiMessage = { id: "a2", role: "assistant", text: "Finished it.", status: "complete" };
      useChatStore.setState({ messages: outOfSteps(tookOver) });
      await useChatStore.getState().send("thanks", { connectionId: 1, modelId: "m1" }, { agent: true });

      // Some local models refuse two assistant messages in a row.
      const history = vi.mocked(commands.runAgent).mock.calls[0][3];
      expect(history.map((h) => h.role)).toEqual(["user", "assistant", "user", "assistant", "user"]);
      expect(history[3].content).toContain("used up its 25 steps");
      expect(history[3].content).toMatch(/\n\nFinished it\.$/);
    });

    it("asks a plain chat again as it was, when the failed reply has nothing to hand over", async () => {
      useChatStore.setState({
        messages: [
          { id: "u1", role: "user", text: "Hi", status: "complete" },
          { id: "a1", role: "assistant", text: "", status: "error", request: { system: "Be brief." }, commandError: { kind: "keyMissing" } },
        ],
      });
      await useChatStore.getState().retry("a1", { connectionId: 2, modelId: "m2" });
      expect(commands.runAgent).not.toHaveBeenCalled();
      const history = vi.mocked(commands.sendMessage).mock.calls[0][3];
      expect(history).toEqual([
        { role: "system", content: "Be brief." },
        { role: "user", content: "Hi" },
      ]);
    });

    it("won't turn Hyper Mode back on, or give a task to a model without tools", async () => {
      useChatStore.setState({
        messages: failedTask.map((m) => (m.id === "a1" ? { ...m, request: { agent: true, hyper: true } } : m)),
      });
      expect(await useChatStore.getState().retry("a1", { connectionId: 2, modelId: "m2" })).toMatch(/Hyper Mode/);
      useChatStore.setState({ messages: failedTask });
      expect(await useChatStore.getState().retry("a1", { connectionId: 3, modelId: "m3" })).toMatch(/can't use tools/);
      expect(commands.runAgent).not.toHaveBeenCalled();
      expect(useChatStore.getState().messages).toHaveLength(4);
    });

    it("only a failed reply can be retried", async () => {
      expect(await useChatStore.getState().retry("a0", { connectionId: 2, modelId: "m2" })).toBeNull();
      expect(commands.sendMessage).not.toHaveBeenCalled();
      expect(commands.runAgent).not.toHaveBeenCalled();
    });

    it("remembers how a reply was asked for after a restart", async () => {
      const { fromStored, toStored } = await import("./persist");
      const back = fromStored(toStored(failedTask[3]));
      expect(back.request).toEqual({ agent: true, reviewAtEnd: true });
    });
  });
});
