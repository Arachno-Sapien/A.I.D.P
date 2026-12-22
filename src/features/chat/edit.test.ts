import { beforeEach, describe, expect, it, vi } from "vitest";
import type { NewMessage } from "../../lib/bindings";

vi.mock("../../lib/bindings", () => ({
  commands: {
    sendMessage: vi.fn(),
    runAgent: vi.fn(),
    stopReply: vi.fn(),
    createConversation: vi.fn(),
    appendMessage: vi.fn(),
    loadMessages: vi.fn(),
    deleteMessagesFrom: vi.fn(),
    discardAttachment: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    listConnections: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    chatModels: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage = (_: unknown) => {};
  },
}));

import { commands } from "../../lib/bindings";
import { useModelsStore } from "../models/store";
import { fromStored, toStored } from "./persist";
import { canTryAgain, createChatStore, NO_VISION, type UiMessage } from "./store";

const model = { connectionId: 1, modelId: "m1" };
const image = { id: "i1", name: "a.png", mime: "image/png", size: 1, kind: "image" as const, warning: null };
const waiting = { ...image, id: "i2", name: "later.png" };

/** A database that keeps what it is given, and replies that finish at once. */
let rows: (NewMessage & { id: number })[] = [];
let nextId = 1;
type Sent = { content: string; attachments?: { id: string }[] }[];
let sent: Sent[] = [];

function fakeBackend() {
  rows = [];
  nextId = 1;
  sent = [];
  vi.mocked(commands.createConversation).mockResolvedValue({
    status: "ok",
    data: { id: 7, title: "t", workspacePath: null, updatedAt: 1, pinned: false, archived: false },
  });
  vi.mocked(commands.appendMessage).mockImplementation(async (_, m) => {
    rows.push({ ...m, id: nextId });
    return { status: "ok", data: nextId++ };
  });
  vi.mocked(commands.deleteMessagesFrom).mockImplementation(async (_, from) => {
    rows = rows.filter((r) => r.id < from);
    return { status: "ok", data: null };
  });
  vi.mocked(commands.loadMessages).mockImplementation(async () => ({
    status: "ok",
    data: rows.map((r) => ({ ...r, createdAt: 1 })) as never,
  }));
}

function chat() {
  const store = createChatStore("chat");
  const answer = async (history: unknown, onEvent: unknown) => {
    sent.push(history as Sent);
    const reply = `reply ${sent.length}`;
    const channel = onEvent as { onmessage: (e: unknown) => void };
    channel.onmessage({ event: "delta", data: reply });
    channel.onmessage({ event: "done", data: {} });
    return { status: "ok" as const, data: null };
  };
  vi.mocked(commands.sendMessage).mockImplementation((_s, _c, _m, history, onEvent) =>
    answer(history, onEvent),
  );
  vi.mocked(commands.runAgent).mockImplementation((_s, _c, _m, history, _o, onEvent) =>
    answer(history, onEvent),
  );
  return store;
}

const texts = (store: ReturnType<typeof chat>) => store.getState().messages.map((m) => m.text);
const settle = () => new Promise((r) => setTimeout(r));

async function twoExchanges() {
  const store = chat();
  store.setState({ pending: [image] });
  await store.getState().send("one", model);
  await store.getState().send("two", model);
  await settle();
  return store;
}

describe("edit and try again", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    fakeBackend();
    useModelsStore.setState({ chatModels: [] });
  });

  it("keeps the database id of each saved message, live and reloaded", async () => {
    const store = await twoExchanges();
    expect(store.getState().messages.map((m) => m.savedId)).toEqual([1, 2, 3, 4]);
    await store.getState().load(7);
    expect(store.getState().messages.map((m) => m.savedId)).toEqual([1, 2, 3, 4]);
  });

  it("edit removes that message and the later ones, and sends it with its own files", async () => {
    const store = await twoExchanges();
    store.setState({ pending: [waiting] });
    await store.getState().edit(store.getState().messages[0].id, "  uno  ", model);
    await settle();

    expect(commands.deleteMessagesFrom).toHaveBeenCalledWith(7, 1);
    expect(texts(store)).toEqual(["uno", "reply 3"]);
    expect(sent[2]).toEqual([{ role: "user", content: "uno", attachments: [{ id: "i1", name: "a.png" }] }]);
    expect(store.getState().pending).toEqual([waiting]);
    expect(store.getState().streaming).toBe(false);

    // What a restart would load is what is on screen.
    const shown = store.getState().messages.map((m) => [m.role, m.text, m.savedId, m.attachments]);
    await store.getState().load(7);
    expect(store.getState().messages.map((m) => [m.role, m.text, m.savedId, m.attachments])).toEqual(shown);
  });

  it("edit in Hyper Mode goes to the agent", async () => {
    const store = chat();
    await store.getState().send("one", model);
    await store.getState().edit(store.getState().messages[0].id, "uno", model, { agent: true, hyper: true });
    expect(commands.runAgent).toHaveBeenCalledTimes(1);
    expect(texts(store)).toEqual(["uno", "reply 2"]);
  });

  it("try again replaces the last reply and asks the same thing", async () => {
    const store = await twoExchanges();
    store.setState({ pending: [waiting] });
    await store.getState().tryAgain(store.getState().messages[3].id, { connectionId: 2, modelId: "m2" });
    await settle();

    expect(commands.deleteMessagesFrom).toHaveBeenCalledWith(7, 4);
    expect(texts(store)).toEqual(["one", "reply 1", "two", "reply 3"]);
    expect(sent[2]).toEqual(sent[1]);
    expect(rows.map((r) => r.modelRef)).toEqual([null, "1:m1", null, "2:m2"]);
    expect(store.getState().pending).toEqual([waiting]);
  });

  it("try again refuses anything but the last complete or stopped reply outside Hyper Mode", async () => {
    const store = await twoExchanges();
    const [, first, asked, last] = store.getState().messages;
    for (const id of [first.id, asked.id]) await store.getState().tryAgain(id, model);
    for (const change of [{ status: "error" as const }, { parts: [] }]) {
      store.setState({ messages: [...store.getState().messages.slice(0, 3), { ...last, ...change }] });
      await store.getState().tryAgain(last.id, model);
    }
    expect(commands.deleteMessagesFrom).not.toHaveBeenCalled();
    expect(sent).toHaveLength(2);
  });

  it.each([
    ["with its request", { agent: true as const, hyper: true as const }],
    ["saved before requests were", undefined],
  ])("never tries an agent's reply again after a restart, %s", async (_, request) => {
    const store = chat();
    const saved: UiMessage = {
      id: "a", role: "assistant", text: "Done.", status: "complete", hyper: true,
      parts: [{ kind: "text", text: "Done." }], request,
    };
    const reply = fromStored({
      id: 2, role: "assistant", contentParts: toStored(saved), modelRef: null, modelName: null,
      status: "complete", errorKind: null, tokensIn: null, tokensOut: null, createdAt: 1,
    });
    expect(canTryAgain(reply)).toBe(false);
    store.setState({
      conversationId: 7,
      messages: [{ id: "u", savedId: 1, role: "user", text: "go", status: "complete" }, reply],
    });
    await store.getState().tryAgain(reply.id, model);
    expect(commands.deleteMessagesFrom).not.toHaveBeenCalled();
    expect(sent).toHaveLength(0);
    expect(store.getState().messages).toHaveLength(2);
  });

  it("refuses before anything is removed", async () => {
    const store = await twoExchanges();
    const [first, , , last] = store.getState().messages;
    store.setState({ messages: store.getState().messages.map((m) => ({ ...m })) });
    useModelsStore.setState({ chatModels: [{ ...model, supportsVision: false } as any] });
    await store.getState().edit(first.id, "uno", model);
    expect(store.getState().attachNotice).toBe(NO_VISION);
    useModelsStore.setState({ chatModels: [] });

    await store.getState().edit(store.getState().messages[2].id, "   ", model);
    store.setState({ streaming: true });
    await store.getState().edit(first.id, "uno", model);
    await store.getState().tryAgain(last.id, model);

    expect(commands.deleteMessagesFrom).not.toHaveBeenCalled();
    expect(store.getState().messages).toHaveLength(4);
    expect(sent).toHaveLength(2);
  });

  it("a failed delete says so and changes nothing", async () => {
    const store = await twoExchanges();
    vi.mocked(commands.deleteMessagesFrom).mockResolvedValue({ status: "error", error: { kind: "notFound" } });
    await store.getState().edit(store.getState().messages[0].id, "uno", model);
    expect(store.getState().saveError).toBe("Couldn't remove the old messages, so nothing was changed.");
    expect(texts(store)).toEqual(["one", "reply 1", "two", "reply 2"]);
    expect(sent).toHaveLength(2);
    expect(store.getState().streaming).toBe(false);
  });

  it("waits for a reply still being saved, so it can't come back", async () => {
    const store = chat();
    await store.getState().send("one", model);
    let save: () => void = () => {};
    const keep = vi.mocked(commands.appendMessage).getMockImplementation()!;
    vi.mocked(commands.appendMessage).mockImplementation(async (c, m) => {
      if (m.role === "assistant") await new Promise<void>((r) => (save = r));
      return keep(c, m);
    });
    await store.getState().send("two", model);
    vi.mocked(commands.appendMessage).mockImplementation(keep);

    const done = store.getState().tryAgain(store.getState().messages[3].id, model);
    await settle();
    // Held: nothing is cut yet, and a second click does nothing.
    expect(commands.deleteMessagesFrom).not.toHaveBeenCalled();
    void store.getState().tryAgain(store.getState().messages[3].id, model);
    save();
    await done;
    await settle();

    expect(commands.deleteMessagesFrom).toHaveBeenCalledTimes(1);
    expect(commands.deleteMessagesFrom).toHaveBeenCalledWith(7, 4);
    expect(rows.map((r) => r.id)).toEqual([1, 2, 3, 5]);
    expect(sent).toHaveLength(3);
  });

  it("does not cut or send once another chat is open", async () => {
    const store = await twoExchanges();
    const done = store.getState().edit(store.getState().messages[0].id, "uno", model);
    store.setState({ conversationId: 8, messages: [] });
    await done;
    expect(commands.deleteMessagesFrom).not.toHaveBeenCalled();
    expect(sent).toHaveLength(2);
    expect(store.getState().messages).toEqual([]);
  });

  it("cuts only the screen when nothing there was saved", async () => {
    vi.mocked(commands.appendMessage).mockResolvedValue({ status: "error", error: { kind: "notFound" } });
    const store = chat();
    await store.getState().send("one", model);
    await store.getState().edit(store.getState().messages[0].id, "uno", model);
    expect(commands.deleteMessagesFrom).not.toHaveBeenCalled();
    expect(texts(store)).toEqual(["uno", "reply 2"]);
  });
});
