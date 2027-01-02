import { Channel } from "@tauri-apps/api/core";
import { create } from "zustand";
import {
  commands,
  type AppError,
  type Attachment_Deserialize,
  type ChatEvent,
  type ChatEvent_Deserialize,
  type ChatInput_Deserialize,
  type ChatSurface,
  type Conversation,
  type ProviderError,
  type ToolAction,
  type ToolOutcome,
} from "../../lib/bindings";
import { useModelsStore } from "../models/store";
import { appErrorText } from "./appErrorText";
import { errorText } from "./errorText";
import { fromStored, toStored } from "./persist";
import { attemptSummary, CARRY_ON, fitHistory } from "./retry";

export type MessageStatus = "streaming" | "complete" | "stopped" | "error";

/** A file attached to a message; Rust holds the bytes (decision 0019). */
export type MessageAttachment = Attachment_Deserialize;

export const MAX_ATTACHMENTS = 5;
export const NO_VISION = "This model can't read images";
/** The largest file Rust takes (a PDF's limit); a bigger paste is refused unread. */
const MAX_FILE_BYTES = 20 * 1024 * 1024;

/** Every chat's store, so a file another composer still holds isn't thrown away. */
const allStores: Array<{ getState(): Pick<ChatStore, "pending"> }> = [];

/** Lets Rust remove a file no composer holds any more (it keeps one a saved message uses). */
export function discardUnlessPending(id: string) {
  if (allStores.some((s) => s.getState().pending.some((a) => a.id === id))) return;
  void commands.discardAttachment(id);
}

/** A file's bytes as base64, for `attach_bytes`. */
async function toBase64(file: Blob): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

/** What the model gets of a message's attachments: their IDs and names. */
function attachmentRefs(list?: MessageAttachment[]) {
  return list && list.length > 0
    ? { attachments: list.map(({ id, name }) => ({ id, name })) }
    : {};
}

/** A streamed chunk joins the last text part, or starts one after a tool step. */
function withText(parts: MessagePart[] | undefined, text: string) {
  if (!parts) return parts;
  const last = parts[parts.length - 1];
  return last?.kind === "text"
    ? [...parts.slice(0, -1), { kind: "text" as const, text: last.text + text }]
    : [...parts, { kind: "text" as const, text }];
}

/** Steps still running when the reply ends are shown as stopped. */
function withStepsStopped(parts: MessagePart[] | undefined) {
  return parts?.map((p) =>
    p.kind === "step" && !p.step.outcome
      ? { kind: "step" as const, step: { ...p.step, outcome: { status: "stopped" as const } } }
      : p,
  );
}

export interface ApplyTarget {
  path: string;
  selection: string | null;
}

export interface ToolStep {
  id: number;
  action: ToolAction;
  needsAnswer: boolean;
  answered?: boolean;
  outcome?: ToolOutcome;
  /** Part of a Hyper Mode run, where only a risky step asks (decision 0036). */
  hyper?: boolean;
}

export type MessagePart =
  | { kind: "text"; text: string }
  | { kind: "step"; step: ToolStep };

export interface SendExtra {
  content?: string;
  system?: string;
  chips?: string[];
  target?: ApplyTarget;
  agent?: boolean;
  /** Agent edits are written without asking and reviewed at the end (decision 0028). */
  reviewAtEnd?: boolean;
  /** Commands run without asking for this task (decision 0030). */
  runCommands?: boolean;
  /** Hyper Mode: everything but a risky step goes ahead (decision 0036). Needs `agent`. */
  hyper?: boolean;
}

/** How a reply was asked for, so Retry with can ask again the same way. */
export interface ReplyRequest {
  agent?: true;
  hyper?: true;
  reviewAtEnd?: true;
  system?: string;
}

export interface UiMessage {
  id: string;
  /** Its row in the database, once saved. */
  savedId?: number;
  role: "user" | "assistant";
  text: string;
  content?: string;
  chips?: string[];
  target?: ApplyTarget;
  parts?: MessagePart[];
  attachments?: MessageAttachment[];
  status: MessageStatus;
  modelRef?: string;
  modelName?: string;
  error?: ProviderError;
  commandError?: AppError;
  /** The model ignored the effort level, so it was turned off for that model. */
  effortIgnored?: boolean;
  /** The reply reached its length limit; what is here still goes along with later messages. */
  cutOff?: boolean;
  /** The reply of a Hyper Mode run. */
  hyper?: boolean;
  request?: ReplyRequest;
}

/**
 * Whether a reply can be asked for again. Never an agent's (it has `parts`, saved
 * ones too): running its task again could repeat what it did (decision 0047).
 */
export function canTryAgain(m: UiMessage): boolean {
  return m.role === "assistant" && (m.status === "complete" || m.status === "stopped") && !m.parts;
}

export interface ChatHooks {
  onToolCall?(step: ToolStep): void;
  onToolResult?(step: ToolStep): void;
  /** Where the Review at end switch is now; the workspace imports chat, not the reverse. */
  reviewAtEndOn?(): boolean;
}

export interface ChatStore {
  messages: UiMessage[];
  streaming: boolean;
  conversationId: number | null;
  /** Set by the first openPlace, so coming back to Chat doesn't reload it mid-reply. */
  opened: boolean;
  place: string | null;
  conversations: Conversation[];
  saveError: string | null;
  /** The message being written: here so it outlives the composer. */
  draft: string;
  /** Files attached to the message being written. */
  pending: MessageAttachment[];
  /** Why a file wasn't attached, or why the message can't be sent. */
  attachNotice: string | null;
  /** The Hyper Mode switch (decision 0036): off at every start. */
  hyper: boolean;

  setHyper(on: boolean): void;
  setDraft(text: string): void;
  addAttachments(list: MessageAttachment[], refused?: string[]): void;
  removeAttachment(id: string): void;
  pickAttachments(): Promise<void>;
  pasteFiles(files: File[]): Promise<void>;
  openPlace(place: string | null): Promise<void>;
  load(id: number): Promise<void>;
  startNew(): void;
  remove(id: number): Promise<void>;
  setPinned(id: number, pinned: boolean): Promise<void>;
  setArchived(id: number, archived: boolean): Promise<void>;

  send(
    text: string,
    model: { connectionId: number; modelId: string },
    extra?: SendExtra,
  ): Promise<void>;
  /**
   * Asks again with another model after reply `id` failed, with what the failed one did
   * and wrote. A message says why it can't, or `null`.
   */
  retry(id: string, model: { connectionId: number; modelId: string }): Promise<string | null>;
  /**
   * Sends `text` in place of message `id`: it and everything after it are removed
   * first. It keeps the message's own files.
   */
  edit(
    id: string,
    text: string,
    model: { connectionId: number; modelId: string },
    extra?: SendExtra,
  ): Promise<void>;
  /** Removes the last reply and asks for it again with `model`. */
  tryAgain(id: string, model: { connectionId: number; modelId: string }): Promise<void>;
  stop(): Promise<void>;
  applyEvent(id: string, ev: ChatEvent, convId?: number | null): void;
  answer(id: number, approve: boolean): Promise<boolean>;
}

export const createChatStore = (surface: ChatSurface, hooks?: ChatHooks) => {
  const inFlightReplies = new Map<
    string,
    { message: UiMessage; convId: number | null }
  >();
  // True from Send until the reply starts streaming: a second Send in between
  // (Enter twice, with only attachments to send) would post the message twice.
  let sending = false;
  /** Replies still being saved: a cut waits for them, or one would come back after it. */
  const saving = new Set<Promise<unknown>>();

  /**
   * The messages a request takes along: finished ones with their files, and what a run
   * that used up its steps did, so the next message can carry it on.
   */
  const historyOf = (messages: UiMessage[], system?: string) => {
    const history: ChatInput_Deserialize[] = system ? [{ role: "system", content: system }] : [];
    for (const m of messages) {
      const finished =
        (m.status === "complete" || m.status === "stopped") &&
        (m.text.trim() !== "" || (m.attachments?.length ?? 0) > 0);
      const content =
        m.error?.kind === "stepLimit"
          ? attemptSummary(m, errorText(m.error))
          : finished
            ? (m.content ?? m.text)
            : null;
      if (content === null) continue;
      const last = history[history.length - 1];
      if (m.role === "assistant" && last?.role === "assistant") {
        // Another model took such a run over. Some local models refuse two assistant
        // messages in a row, so both go as one.
        last.content += `\n\n${content}`;
      } else {
        history.push({ role: m.role, content, ...attachmentRefs(m.attachments) });
      }
    }
    return history;
  };

  /** Runs a reply whose placeholder is on screen, and marks it failed if it can't start. */
  const run = async (
    assistantId: string,
    history: ChatInput_Deserialize[],
    model: { connectionId: number; modelId: string },
    options: { agent: boolean; hyper: boolean; reviewAtEnd: boolean; runCommands: boolean },
    activeConvId: number | null,
  ) => {
    const channel = new Channel<ChatEvent_Deserialize>();
    channel.onmessage = (ev: ChatEvent_Deserialize) => {
      store.getState().applyEvent(assistantId, ev, activeConvId);
    };

    const res = options.agent
      ? await commands.runAgent(
          surface,
          model.connectionId,
          model.modelId,
          history,
          {
            reviewAtEnd: options.reviewAtEnd,
            runCommands: options.runCommands,
            hyper: options.hyper,
          },
          channel,
        )
      : await commands.sendMessage(surface, model.connectionId, model.modelId, history, channel);
    if (res.status === "error") {
      inFlightReplies.delete(assistantId);
      store.setState((state) => ({
        messages: state.messages.map((m) =>
          m.id === assistantId ? { ...m, status: "error", commandError: res.error } : m,
        ),
        streaming: false,
      }));
    }
  };

  const knownModel = (model: { connectionId: number; modelId: string }) =>
    useModelsStore
      .getState()
      .chatModels.find(
        (m) => m.connectionId === model.connectionId && m.modelId === model.modelId,
      );

  // Rust refuses this too; stopping here keeps the message and its files.
  const cannotRead = (
    model: { connectionId: number; modelId: string },
    files: MessageAttachment[],
  ) => knownModel(model)?.supportsVision === false && files.some((a) => a.kind === "image");

  /** Puts a new message and its reply on screen, saves the message and runs the reply. */
  const post = async (
    trimmed: string,
    files: MessageAttachment[],
    model: { connectionId: number; modelId: string },
    extra?: SendExtra,
  ) => {
    const { setState: set, getState: get } = store;
    const known = knownModel(model);
    const isAgent = Boolean(extra?.agent);
    const modelRef = `${model.connectionId}:${model.modelId}`;
    const modelName = known?.displayName || known?.modelId || model.modelId;
    const assistantId = crypto.randomUUID();
    const history: ChatInput_Deserialize[] = [];
    let activeConvId = get().conversationId;

    const userMessage: UiMessage = {
      id: crypto.randomUUID(),
      role: "user",
      text: trimmed,
      content: extra?.content,
      chips: extra?.chips,
      attachments: files.length > 0 ? files : undefined,
      status: "complete",
    };
    const assistantPlaceholder: UiMessage = {
      id: assistantId,
      role: "assistant",
      text: "",
      target: extra?.target,
      parts: isAgent ? [] : undefined,
      status: "streaming",
      modelRef,
      modelName,
      ...(extra?.hyper ? { hyper: true } : {}),
      request: {
        ...(isAgent ? { agent: true } : {}),
        ...(extra?.hyper ? { hyper: true } : {}),
        ...(extra?.reviewAtEnd ? { reviewAtEnd: true } : {}),
        ...(extra?.system && !isAgent ? { system: extra.system } : {}),
      },
    };

    // History and the lock come before the first await: while the message is
    // saved the user can't switch chats, and the history can't pick up another
    // chat's messages.
    history.push(...historyOf(get().messages, isAgent ? undefined : extra?.system));
    history.push({
      role: "user",
      content: extra?.content ?? trimmed,
      ...attachmentRefs(files),
    });
    set({ streaming: true, attachNotice: null, saveError: null });

    sending = true;
    try {
      if (activeConvId === null) {
        const createRes = await commands.createConversation(
          trimmed || files[0].name,
          get().place,
        );
        if (createRes.status === "ok") {
          activeConvId = createRes.data.id;
          set((state) => ({
            // Still on the new chat, unless another was opened meanwhile.
            conversationId:
              state.conversationId === null ? activeConvId : state.conversationId,
            conversations: [createRes.data, ...state.conversations],
          }));
        } else {
          set({ saveError: "Couldn't save this message." });
        }
      }

      if (activeConvId !== null) {
        const appendRes = await commands.appendMessage(activeConvId, {
          role: "user",
          contentParts: toStored(userMessage),
          modelRef: null,
          modelName: null,
          status: "complete",
          errorKind: null,
          tokensIn: null,
          tokensOut: null,
        });
        if (appendRes.status === "error") {
          set({ saveError: "Couldn't save this message." });
        } else {
          userMessage.savedId = appendRes.data;
        }
      }

      inFlightReplies.set(assistantId, {
        message: assistantPlaceholder,
        convId: activeConvId,
      });

      set((state) => ({
        conversations: state.conversations.map((c) =>
          c.id === activeConvId ? { ...c, archived: false } : c,
        ),
        // The reply is still saved to its own chat if another is open now.
        messages:
          state.conversationId === activeConvId
            ? [...state.messages, userMessage, assistantPlaceholder]
            : state.messages,
      }));
    } catch (e) {
      set({ streaming: inFlightReplies.size > 0 });
      throw e;
    } finally {
      sending = false;
    }

    await run(
      assistantId,
      history,
      model,
      {
        agent: isAgent,
        hyper: extra?.hyper ?? false,
        reviewAtEnd: extra?.reviewAtEnd ?? false,
        runCommands: extra?.runCommands ?? false,
      },
      activeConvId,
    );
  };

  /**
   * Removes message `id` and what follows it, from the database first. False, with
   * nothing removed, when that fails or another chat was opened meanwhile. Sends
   * are held off from the start, so a second click can't cut twice; on true the
   * caller puts its reply on screen at once.
   */
  const cut = async (id: string): Promise<boolean> => {
    const { setState: set, getState: get } = store;
    const convId = get().conversationId;
    let done = false;
    sending = true;
    set({ streaming: true, saveError: null });
    try {
      await Promise.allSettled(saving);
      if (get().conversationId !== convId) return false;
      // Read after the wait: saved replies have their ids now.
      const messages = get().messages;
      const at = messages.findIndex((m) => m.id === id);
      if (at < 0) return false;
      const from = messages.slice(at).find((m) => m.savedId !== undefined)?.savedId;
      if (convId !== null && from !== undefined) {
        const res = await commands.deleteMessagesFrom(convId, from);
        if (res.status === "error") {
          set({ saveError: "Couldn't remove the old messages, so nothing was changed." });
          return false;
        }
        if (get().conversationId !== convId) return false;
      }
      set({ messages: get().messages.slice(0, at) });
      done = true;
      return true;
    } finally {
      sending = false;
      if (!done) set({ streaming: inFlightReplies.size > 0 });
    }
  };

  /** Puts a new reply under the messages on screen and runs it, as `request` says. */
  const askAgain = async (
    history: ChatInput_Deserialize[],
    model: { connectionId: number; modelId: string },
    request: ReplyRequest,
    target?: ApplyTarget,
  ) => {
    const { setState: set, getState: get } = store;
    const known = knownModel(model);
    const placeholder: UiMessage = {
      id: crypto.randomUUID(),
      role: "assistant",
      text: "",
      target,
      parts: request.agent ? [] : undefined,
      status: "streaming",
      modelRef: `${model.connectionId}:${model.modelId}`,
      modelName: known?.displayName || known?.modelId || model.modelId,
      ...(request.hyper ? { hyper: true } : {}),
      request,
    };
    const convId = get().conversationId;
    inFlightReplies.set(placeholder.id, { message: placeholder, convId });
    set((state) => ({ messages: [...state.messages, placeholder], streaming: true }));
    await run(
      placeholder.id,
      history,
      model,
      {
        agent: Boolean(request.agent),
        hyper: Boolean(request.hyper),
        reviewAtEnd: Boolean(request.reviewAtEnd),
        // Asked for one task, so asking again asks for its commands again.
        runCommands: false,
      },
      convId,
    );
  };

  const store = create<ChatStore>((set, get) => ({
    messages: [],
    streaming: false,
    conversationId: null,
    opened: false,
    place: null,
    conversations: [],
    saveError: null,
    draft: "",
    pending: [],
    attachNotice: null,
    hyper: false,

    setHyper: (on: boolean) => set({ hyper: on }),
    setDraft: (text: string) => set({ draft: text }),

    addAttachments: (list: MessageAttachment[], refused: string[] = []) => {
      const pending = [...get().pending];
      const notes = [...refused];
      for (const attachment of list) {
        if (pending.some((p) => p.id === attachment.id)) continue;
        if (pending.length >= MAX_ATTACHMENTS) {
          notes.push(`A message takes at most ${MAX_ATTACHMENTS} attachments.`);
          break;
        }
        pending.push(attachment);
      }
      set({ pending, attachNotice: notes.length > 0 ? notes.join("\n") : null });
    },

    removeAttachment: (id: string) => {
      set({ pending: get().pending.filter((a) => a.id !== id), attachNotice: null });
      discardUnlessPending(id);
    },

    // Rust opens the dialog and reads the files; the UI never sees a path.
    pickAttachments: async () => {
      const res = await commands.pickAttachments();
      if (res.status === "ok") {
        get().addAttachments(res.data.added, res.data.refused);
      } else {
        set({ attachNotice: "Couldn't open those files." });
      }
    },

    pasteFiles: async (files: File[]) => {
      const added: MessageAttachment[] = [];
      const refused: string[] = [];
      for (const file of files) {
        const name = file.name || "pasted-image.png";
        // As for a picked file: too large is refused before anything is read.
        if (file.size > MAX_FILE_BYTES) {
          refused.push(`${name} is larger than 20 MB`);
          continue;
        }
        let data: string;
        try {
          data = await toBase64(file);
        } catch {
          // A pasted folder, or a file gone since it was copied.
          refused.push(`${name} couldn't be opened`);
          continue;
        }
        const res = await commands.attachBytes(name, data);
        if (res.status === "ok") {
          added.push(res.data);
        } else {
          refused.push(
            res.error.kind === "invalidInput"
              ? res.error.message
              : `${name} couldn't be attached.`,
          );
        }
      }
      get().addAttachments(added, refused);
    },

    openPlace: async (place: string | null) => {
      // A message half written for one place must not turn up in another.
      if (place !== get().place) set({ draft: "" });
      // Hyper Mode was turned on for the folder that was open.
      set({ place, opened: true, hyper: false });
      const res = await commands.listConversations(place);
      if (res.status === "ok") {
        const conversations = res.data;
        set({ conversations });
        const unarchived = conversations.filter((c) => !c.archived);
        if (unarchived.length > 0) {
          await get().load(unarchived[0].id);
        } else {
          get().startNew();
        }
      }
    },

    load: async (id: number) => {
      const res = await commands.loadMessages(id);
      if (res.status === "ok") {
        set({
          conversationId: id,
          messages: res.data.map(fromStored),
          streaming: false,
          saveError: null,
        });
      }
    },

    startNew: () => {
      set({
        conversationId: null,
        messages: [],
        streaming: false,
        saveError: null,
      });
    },

    setPinned: async (id: number, pinned: boolean) => {
      // The list changes only once the database has.
      const res = await commands.setConversationPinned(id, pinned);
      if (res.status !== "ok") return;
      set((state) => ({
        conversations: state.conversations.map((c) =>
          c.id === id ? { ...c, pinned } : c,
        ),
      }));
    },

    setArchived: async (id: number, archived: boolean) => {
      const res = await commands.setConversationArchived(id, archived);
      if (res.status !== "ok") return;
      const updated = get().conversations.map((c) =>
        c.id === id ? { ...c, archived, pinned: archived ? false : c.pinned } : c,
      );
      set({ conversations: updated });
      if (archived && get().conversationId === id) {
        const nextUnarchived = updated.filter((c) => !c.archived);
        if (nextUnarchived.length > 0) {
          await get().load(nextUnarchived[0].id);
        } else {
          get().startNew();
        }
      }
    },

    remove: async (id: number) => {
      // The list changes only once the database has.
      const res = await commands.deleteConversation(id);
      if (res.status !== "ok") return;
      const remaining = get().conversations.filter((c) => c.id !== id);
      set({ conversations: remaining });
      if (get().conversationId === id) {
        const nextUnarchived = remaining.filter((c) => !c.archived);
        if (nextUnarchived.length > 0 && get().place === null) {
          await get().load(nextUnarchived[0].id);
        } else {
          get().startNew();
        }
      }
    },

    send: async (
      text: string,
      model: { connectionId: number; modelId: string },
      extra?: SendExtra,
    ) => {
      const trimmed = text.trim();
      const pending = get().pending;
      if ((!trimmed && pending.length === 0) || get().streaming || sending) {
        return;
      }
      if (cannotRead(model, pending)) {
        set({ attachNotice: NO_VISION });
        return;
      }
      // Only the files this message takes leave the composer.
      set((state) => ({
        pending: state.pending.filter((p) => !pending.some((q) => q.id === p.id)),
      }));
      await post(trimmed, pending, model, extra);
    },

    edit: async (id, text, model, extra) => {
      const message = get().messages.find((m) => m.id === id);
      const trimmed = text.trim();
      const files = message?.attachments ?? [];
      if (message?.role !== "user" || (!trimmed && files.length === 0)) return;
      if (get().streaming || sending) return;
      if (cannotRead(model, files)) {
        set({ attachNotice: NO_VISION });
        return;
      }
      if (await cut(id)) await post(trimmed, files, model, extra);
    },

    tryAgain: async (id, model) => {
      const messages = get().messages;
      const reply = messages[messages.length - 1];
      if (reply?.id !== id || !canTryAgain(reply)) return;
      if (get().streaming || sending) return;
      let askedAt = messages.length - 2;
      while (askedAt >= 0 && messages[askedAt].role !== "user") askedAt -= 1;
      const asked = messages[askedAt];
      if (!asked) return;
      if (cannotRead(model, asked.attachments ?? [])) {
        set({ attachNotice: NO_VISION });
        return;
      }
      const request = reply.request ?? {};
      const history = historyOf(messages.slice(0, askedAt), request.system);
      history.push({ role: "user", content: asked.content ?? asked.text, ...attachmentRefs(asked.attachments) });
      if (await cut(id)) await askAgain(history, model, request, reply.target);
    },

    retry: async (id, model) => {
      const messages = get().messages;
      const at = messages.findIndex((m) => m.id === id);
      const failed = messages[at];
      if (!failed || failed.status !== "error" || get().streaming || sending) return null;
      let askedAt = at - 1;
      while (askedAt >= 0 && messages[askedAt].role !== "user") askedAt -= 1;
      const asked = messages[askedAt];
      if (!asked) return null;
      const request = failed.request ?? {};
      // Hyper Mode was turned off since: it must not come back on by itself.
      if (request.hyper && !get().hyper) {
        return "Turn Hyper Mode back on to carry on this task.";
      }
      // The same for Review at end: edits would reach the disk without asking.
      if (request.reviewAtEnd && hooks?.reviewAtEndOn?.() === false) {
        return "Turn Review at end back on to carry on this task.";
      }

      const known = knownModel(model);
      if (request.agent && known?.supportsTools === false) {
        return "That model can't use tools, so it can't carry on this task.";
      }
      const why = failed.commandError
        ? appErrorText(failed.commandError)
        : failed.error
          ? errorText(failed.error)
          : "unknown";
      const history = historyOf(messages.slice(0, askedAt), request.system);
      history.push({ role: "user", content: asked.content ?? asked.text, ...attachmentRefs(asked.attachments) });
      const summary = attemptSummary(failed, why);
      if (summary) {
        history.push({ role: "assistant", content: summary }, { role: "user", content: CARRY_ON });
      }
      // The next message goes to it too: the first model is likely still out of reach.
      void useModelsStore.getState().select(model);
      await askAgain(fitHistory(history, known?.contextTokens), model, request, failed.target);
      return null;
    },

    applyEvent: (id: string, ev: ChatEvent, convId?: number | null) => {
      const inFlight = inFlightReplies.get(id);
      // The same change goes to the message on screen and to the copy kept
      // for saving a reply whose chat is no longer the one open.
      const change = (fn: (m: UiMessage) => UiMessage) => {
        if (inFlight) inFlight.message = fn(inFlight.message);
        set((state) => ({
          messages: state.messages.map((m) => (m.id === id ? fn(m) : m)),
        }));
      };

      if (ev.event === "delta") {
        change((m) => ({
          ...m,
          text: m.text + ev.data,
          parts: withText(m.parts, ev.data),
        }));
      } else if (ev.event === "toolCall") {
        const step: ToolStep = {
          id: ev.data.id,
          action: ev.data.action,
          needsAnswer: ev.data.needsAnswer,
          ...(inFlight?.message.hyper ? { hyper: true } : {}),
        };
        change((m) =>
          m.parts ? { ...m, parts: [...m.parts, { kind: "step", step }] } : m,
        );
        hooks?.onToolCall?.(step);
      } else if (ev.event === "toolResult") {
        let updatedStep: ToolStep | undefined;
        change((m) =>
          m.parts
            ? {
                ...m,
                parts: m.parts.map((p) => {
                  if (p.kind !== "step" || p.step.id !== ev.data.id) return p;
                  updatedStep = { ...p.step, outcome: ev.data.outcome };
                  return { kind: "step" as const, step: updatedStep };
                }),
              }
            : m,
        );
        if (updatedStep) {
          hooks?.onToolResult?.(updatedStep);
        }
      } else {
        // The reply is over: finished, stopped by the user, or failed.
        inFlightReplies.delete(id);
        const targetConvId =
          inFlight?.convId ??
          (convId !== undefined ? convId : get().conversationId);

        const failed = ev.event === "error" ? ev.data : undefined;
        const isCancelled = failed?.kind === "cancelled";
        const status: MessageStatus = !failed
          ? "complete"
          : isCancelled
            ? "stopped"
            : "error";
        const ignored = ev.event === "done" && ev.data.effortIgnored === true;
        const cutOff = ev.event === "done" && ev.data.cutOff === true;
        // Rust already cleared the level for this model: refresh the picker.
        if (ignored) void useModelsStore.getState().refresh();
        const end = (m: UiMessage): UiMessage => ({
          ...m,
          status,
          ...(ignored ? { effortIgnored: true } : {}),
          ...(cutOff ? { cutOff: true } : {}),
          ...(failed ? { error: isCancelled ? undefined : failed } : {}),
          parts: withStepsStopped(m.parts),
        });

        let endedMsg: UiMessage | undefined;
        set((state) => ({
          messages: state.messages.map((m) => {
            if (m.id !== id) return m;
            endedMsg = end(m);
            return endedMsg;
          }),
          // A late end of an older reply must not unlock a newer one.
          streaming: inFlightReplies.size > 0,
        }));
        if (!endedMsg && inFlight) {
          endedMsg = end(inFlight.message);
        }

        if (targetConvId !== null && endedMsg) {
          const usage =
            ev.event === "done" ? ((ev.data as any)?.usage ?? ev.data) : null;
          const msgToSave: UiMessage = endedMsg;
          const save: Promise<unknown> = commands
            .appendMessage(targetConvId, {
              role: "assistant",
              contentParts: toStored(msgToSave),
              modelRef: msgToSave.modelRef ?? null,
              modelName: msgToSave.modelName ?? null,
              status,
              errorKind: failed && !isCancelled ? failed.kind : null,
              tokensIn: usage?.tokensIn ?? null,
              tokensOut: usage?.tokensOut ?? null,
            })
            .then((res) => {
              if (res.status === "error") {
                set({ saveError: "Couldn't save this message." });
              } else {
                set((state) => ({
                  messages: state.messages.map((m) =>
                    m.id === id ? { ...m, savedId: res.data } : m,
                  ),
                }));
              }
            })
            .finally(() => saving.delete(save));
          saving.add(save);
        }
      }
    },

    answer: async (id: number, approve: boolean) => {
      set((state) => ({
        messages: state.messages.map((m) => {
          if (!m.parts) return m;
          return {
            ...m,
            parts: m.parts.map((p) =>
              p.kind === "step" && p.step.id === id
                ? { ...p, step: { ...p.step, answered: true } }
                : p,
            ),
          };
        }),
      }));
      return await commands.answerTool(id, approve);
    },

    stop: async () => {
      await commands.stopReply(surface);
    },
  }));
  allStores.push(store);
  return store;
};

export const useChatStore = createChatStore("chat");
