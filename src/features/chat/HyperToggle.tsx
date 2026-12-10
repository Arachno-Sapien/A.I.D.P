import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Zap } from "lucide-react";
import { useModelsStore } from "../models/store";
import { ConfirmDialog } from "../workspace/ConfirmDialog";
import type { createChatStore } from "./store";

type Store = ReturnType<typeof createChatStore>;

/** A model known not to take tools can't work in Hyper Mode. */
function useNoTools(): boolean {
  const { chatModels, selected } = useModelsStore(
    useShallow((s) => ({ chatModels: s.chatModels, selected: s.selected })),
  );
  const model = chatModels.find(
    (m) => m.connectionId === selected?.connectionId && m.modelId === selected.modelId,
  );
  return model?.supportsTools === false;
}

/** Whether this chat's next message goes out in Hyper Mode (decision 0036). */
export function useHyper(store: Store): boolean {
  const on = store((s) => s.hyper);
  const noTools = useNoTools();
  return on && !noTools;
}

export interface HyperToggleProps {
  store: Store;
  /** Added to the question before it turns on. */
  note?: string;
  onTurnOn?: () => void;
}

export function HyperToggle({ store, note, onTurnOn }: HyperToggleProps) {
  const [asking, setAsking] = useState(false);
  const streaming = store((s) => s.streaming);
  const hyper = useHyper(store);
  const noTools = useNoTools();
  const { setHyper } = store.getState();

  return (
    <>
      <button
        type="button"
        role="switch"
        aria-checked={hyper}
        disabled={streaming || noTools}
        title={
          noTools
            ? "This model can't use tools"
            : "The AI runs commands, installs software and finishes the task without asking"
        }
        onClick={() => (hyper ? setHyper(false) : setAsking(true))}
        className={`flex items-center gap-1 shrink-0 whitespace-nowrap rounded-full border px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer disabled:cursor-not-allowed disabled:opacity-50 focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none ${
          hyper
            ? "bg-amber-500 border-amber-500 text-black"
            : "border-neutral-700 text-neutral-300 hover:bg-neutral-800"
        }`}
      >
        <Zap size={14} aria-hidden="true" fill={hyper ? "currentColor" : "none"} />
        <span>Hyper Mode</span>
      </button>

      {asking && (
        <ConfirmDialog
          title="Turn on Hyper Mode?"
          message={`The AI will run commands, install software and change files anywhere on this computer, as you, without asking. Installs may accept licence terms for you, and long tasks use a lot of tokens. It asks only before steps that look risky, and that check can't catch everything: a web page or file it reads could trick it into doing harm. Stop ends it at any time. It stays on until you turn it off or close the app.${note ? ` ${note}` : ""}`}
          confirmLabel="Turn on"
          onConfirm={() => {
            setAsking(false);
            onTurnOn?.();
            setHyper(true);
          }}
          onCancel={() => setAsking(false)}
        />
      )}
    </>
  );
}
