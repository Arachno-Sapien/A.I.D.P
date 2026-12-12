import { useId, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { parseModelKey, useModelsStore } from "../models/store";
import type { UiMessage } from "./store";

export type RetryHandler = (
  message: UiMessage,
  model: { connectionId: number; modelId: string },
) => Promise<string | null>;

/** "Retry with: [model]" under a failed reply: carries it on with another model. */
export function RetryWith({ message, onRetry }: { message: UiMessage; onRetry: RetryHandler }) {
  const selectId = useId();
  const { chatModels, ollama } = useModelsStore(
    useShallow((s) => ({ chatModels: s.chatModels, ollama: s.ollama })),
  );
  const needsTools = Boolean(message.request?.agent);
  const reason = (m: (typeof chatModels)[number]) =>
    needsTools && m.supportsTools === false
      ? "can't use tools"
      : m.isLocal && ollama?.state !== "running"
        ? "Ollama stopped"
        : null;
  const key = (m: (typeof chatModels)[number]) => `${m.connectionId}:${m.modelId}`;
  // Another model first: the one that failed is likely still out of reach.
  const usable = chatModels.filter((m) => !reason(m));
  const first = usable.find((m) => key(m) !== message.modelRef) ?? usable[0];
  // Follows the list (it may still be loading) until the user picks one.
  const [picked, setPicked] = useState<string | null>(null);
  const choice = picked ?? (first ? key(first) : "");
  const [note, setNote] = useState<string | null>(null);

  if (chatModels.length === 0) return null;
  const model = parseModelKey(choice);

  return (
    <div className="mt-2 space-y-1">
      <div className="flex flex-wrap items-center gap-2 text-xs text-neutral-300">
        <label htmlFor={selectId}>Retry with:</label>
        <select
          id={selectId}
          value={choice}
          onChange={(e) => setPicked(e.target.value)}
          className="app-inset min-w-0 max-w-full truncate bg-neutral-800 border border-neutral-700/80 rounded px-2 py-1 text-xs text-neutral-100 focus:outline-none focus:border-neutral-600 cursor-pointer"
        >
          {chatModels.map((m) => {
            const why = reason(m);
            return (
              <option key={key(m)} value={key(m)} disabled={why !== null}>
                {m.displayName}
                {m.isLocal ? "" : ` · ${m.connectionLabel}`}
                {why ? ` (${why})` : ""}
              </option>
            );
          })}
        </select>
        <button
          type="button"
          disabled={!model}
          onClick={() => {
            if (!model) return;
            setNote(null);
            void onRetry(message, model).then(setNote);
          }}
          className="px-2.5 py-1 rounded bg-neutral-700 hover:bg-neutral-600 text-neutral-100 font-semibold transition-colors cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
        >
          Retry
        </button>
      </div>
      {note && (
        <p role="alert" className="text-xs text-amber-300">
          {note}
        </p>
      )}
    </div>
  );
}
