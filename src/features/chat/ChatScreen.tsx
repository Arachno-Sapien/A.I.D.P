import { useCallback, useEffect, useRef } from "react";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { PanelLeft } from "lucide-react";
import { Composer } from "./Composer";
import { ConversationList, LIST_MIN, LIST_WIDTH } from "./ConversationList";
import { HyperToggle, useHyper } from "./HyperToggle";
import { MessageList } from "./MessageList";
import type { RetryHandler } from "./RetryWith";
import { ModelPicker } from "./ModelPicker";
import { Splitter } from "../workspace/Splitter";
import { ToolStepView } from "../workspace/ToolStepView";
import { useChatStore, type ToolStep, type UiMessage } from "./store";
import { useModelsStore } from "../models/store";

export const CHAT_MIN = 360;

export interface ChatLayoutState {
  listOpen: boolean;
  listWidth: number;
  setListOpen(open: boolean | ((prev: boolean) => boolean)): void;
  setListWidth(width: number): void;
}

export const useChatLayout = create<ChatLayoutState>((set) => ({
  listOpen: true,
  listWidth: LIST_WIDTH,
  setListOpen: (open) =>
    set((state) => ({
      listOpen: typeof open === "function" ? open(state.listOpen) : open,
    })),
  setListWidth: (width) => set({ listWidth: width }),
}));

export interface ChatScreenProps {
  active?: boolean;
  onStartAdding?: () => void;
  onNavigateToModels?: () => void;
}

export function ChatScreen({
  active = true,
  onStartAdding,
  onNavigateToModels,
}: ChatScreenProps) {
  const { listOpen, listWidth, setListOpen, setListWidth } = useChatLayout();
  const rowRef = useRef<HTMLDivElement>(null);
  // Selectors, not the whole stores: a streamed chunk or an Ollama download
  // line must not re-render the chat list, the picker and the composer.
  const { connections, chatModels, selected, loaded, loadError, ollama } =
    useModelsStore(
      useShallow((s) => ({
        connections: s.connections,
        chatModels: s.chatModels,
        selected: s.selected,
        loaded: s.loaded,
        loadError: s.loadError,
        ollama: s.ollama,
      })),
    );
  const streaming = useChatStore((s) => s.streaming);
  const hyper = useHyper(useChatStore);

  const cloudConnections = connections.filter((c) => c.kind !== "ollama");
  const isOllamaRunning = ollama?.state === "running";

  useEffect(() => {
    if (!active) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.defaultPrevented) return;
      if (e.key.toLowerCase() === "b" && !e.shiftKey && !e.altKey) {
        e.preventDefault();
        setListOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, setListOpen]);

  // Only the first visit opens the newest chat: Chat unmounts when another
  // screen is shown, and reloading on return would drop a streaming reply.
  useEffect(() => {
    const chat = useChatStore.getState();
    if (!chat.opened) {
      void chat.openPlace(null);
    }
  }, []);

  return (
    <div className="app-shell flex flex-col h-full bg-neutral-950 text-neutral-100 font-sans">
      <ModelPicker
        left={
          <button
            type="button"
            aria-label="Chat list"
            aria-pressed={listOpen}
            title="Show or hide the chat list (Ctrl+B)"
            onClick={() => setListOpen((open) => !open)}
            className="text-xs text-neutral-400 hover:text-neutral-200 p-1 rounded hover:bg-neutral-800 transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
          >
            <PanelLeft size={16} aria-hidden="true" />
          </button>
        }
      >
        <HyperToggle store={useChatStore} />
      </ModelPicker>

      <div ref={rowRef} className="flex-1 flex flex-row min-h-0 overflow-x-auto overflow-y-hidden">
        {listOpen && (
          <>
            <ConversationList width={listWidth} />
            <Splitter
              label="Resize chat list"
              width={listWidth}
              min={LIST_MIN}
              max={() => (rowRef.current?.clientWidth ?? 0) - CHAT_MIN}
              grow={1}
              onChange={setListWidth}
              onReset={() => setListWidth(LIST_WIDTH)}
            />
          </>
        )}

        <div className="flex-1 flex flex-col" style={{ minWidth: CHAT_MIN }}>
          {/* Main Content Area */}
          {loaded && loadError ? (
            <div className="flex-1 flex flex-col items-center justify-center-safe min-h-0 overflow-y-auto p-6 text-center">
              <div className="max-w-md w-full bg-neutral-900 border border-red-900/60 rounded-xl p-8 shadow-xl">
                <h2 className="text-base font-semibold text-red-200 mb-2">
                  Unable to load models
                </h2>
                <p className="text-xs text-red-400">{loadError}</p>
              </div>
            </div>
          ) : loaded && chatModels.length === 0 ? (
            cloudConnections.length === 0 && isOllamaRunning ? (
              <div className="flex-1 flex flex-col items-center justify-center-safe min-h-0 overflow-y-auto p-6 text-center">
                <div className="max-w-md w-full bg-neutral-900 border border-neutral-800 rounded-xl p-8 shadow-xl">
                  <h2 className="text-base font-semibold text-white mb-2">
                    Download a local model
                  </h2>
                  <p className="text-xs text-neutral-400 mb-6">
                    Ollama is running. Download a model to start chatting locally.
                  </p>
                  <button
                    type="button"
                    onClick={onNavigateToModels}
                    className="px-4 py-2 text-xs font-semibold text-neutral-900 bg-neutral-100 hover:bg-white rounded-lg transition-colors cursor-pointer"
                  >
                    Go to Models
                  </button>
                </div>
              </div>
            ) : cloudConnections.length === 0 ? (
              <div className="flex-1 flex flex-col items-center justify-center-safe min-h-0 overflow-y-auto p-6 text-center">
                <div className="max-w-md w-full bg-neutral-900 border border-neutral-800 rounded-xl p-8 shadow-xl">
                  <h2 className="text-base font-semibold text-white mb-2">
                    Add a model to start chatting
                  </h2>
                  <p className="text-xs text-neutral-400 mb-6">
                    Connect to OpenAI, Anthropic, OpenRouter, or other providers using
                    your own API key.
                  </p>
                  <button
                    type="button"
                    onClick={onStartAdding}
                    className="px-4 py-2 text-xs font-semibold text-neutral-900 bg-neutral-100 hover:bg-white rounded-lg transition-colors cursor-pointer"
                  >
                    Add a model
                  </button>
                </div>
              </div>
            ) : (
              <div className="flex-1 flex flex-col items-center justify-center-safe min-h-0 overflow-y-auto p-6 text-center">
                <div className="max-w-md w-full bg-neutral-900 border border-neutral-800 rounded-xl p-8 shadow-xl">
                  <h2 className="text-base font-semibold text-white mb-2">
                    Choose which models to use
                  </h2>
                  <p className="text-xs text-neutral-400 mb-6">
                    You have active connections, but haven't selected any models for
                    chat.
                  </p>
                  <button
                    type="button"
                    onClick={onNavigateToModels}
                    className="px-4 py-2 text-xs font-semibold text-neutral-900 bg-neutral-100 hover:bg-white rounded-lg transition-colors cursor-pointer"
                  >
                    Go to Models
                  </button>
                </div>
              </div>
            )
          ) : (
            <ChatMessages />
          )}

          <Composer
            store={useChatStore}
            onSend={(text) => {
              if (selected) {
                const chat = useChatStore.getState();
                void (hyper
                  ? chat.send(text, selected, { agent: true, hyper: true })
                  : chat.send(text, selected));
              }
            }}
            onStop={() => void useChatStore.getState().stop()}
            streaming={streaming}
            disabled={!selected}
            placeholder={hyper ? "Give Hyper Mode a task…" : undefined}
          />
        </div>
      </div>
    </div>
  );
}

// Only the messages re-render on each streamed chunk.
function ChatMessages() {
  const messages = useChatStore((s) => s.messages);
  const streaming = useChatStore((s) => s.streaming);
  const hyper = useHyper(useChatStore);
  // With no model the composer is disabled, so these are not offered either.
  const hasModel = useModelsStore((s) => Boolean(s.selected));
  // As the composer sends: to the model picked now, in Hyper Mode if it is on.
  const edit = useCallback(
    (message: UiMessage, text: string) => {
      const { selected } = useModelsStore.getState();
      if (!selected) return;
      const extra = hyper ? { agent: true, hyper: true } : undefined;
      void useChatStore.getState().edit(message.id, text, selected, extra);
    },
    [hyper],
  );
  return (
    <MessageList
      messages={messages}
      streaming={streaming}
      renderStep={renderStep}
      onRetry={retry}
      onEdit={hasModel ? edit : undefined}
      onTryAgain={hasModel ? tryAgain : undefined}
    />
  );
}

function tryAgain(message: UiMessage) {
  const { selected } = useModelsStore.getState();
  if (selected) void useChatStore.getState().tryAgain(message.id, selected);
}

function retry(...[message, model]: Parameters<RetryHandler>) {
  return useChatStore.getState().retry(message.id, model);
}

// Outside the component, so it is the same on every render (see MessageItem).
function renderStep(step: ToolStep) {
  return <ToolStepView step={step} inChat onAnswer={useChatStore.getState().answer} />;
}
