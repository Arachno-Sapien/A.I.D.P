import { type FormEvent, useEffect, useId, useState } from "react";
import { createPortal } from "react-dom";
import { commands, type CustomHarness } from "../../lib/bindings";
import { appErrorText } from "../chat/appErrorText";
import { ConfirmDialog } from "../workspace/ConfirmDialog";

const inputClass =
  "px-3 py-1.5 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-200 focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none";

/** The user's own coding agents for Open in… (decision 0044). */
export function CodingAgents() {
  const nameId = useId();
  const commandId = useId();
  const commandHintId = useId();

  const [agents, setAgents] = useState<CustomHarness[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [listError, setListError] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [command, setCommand] = useState("");
  const [adding, setAdding] = useState(false);
  const [addError, setAddError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<CustomHarness | null>(null);

  async function reload() {
    const res = await commands.listCustomHarnesses();
    if (res.status === "ok") {
      setAgents(res.data);
      setListError(null);
    } else {
      setListError(appErrorText(res.error));
    }
    setLoaded(true);
  }

  useEffect(() => {
    void reload();
  }, []);

  async function handleAdd(e: FormEvent) {
    e.preventDefault();
    if (adding) return;
    setAdding(true);
    setAddError(null);
    try {
      const res = await commands.addCustomHarness(name, command);
      if (res.status === "ok") {
        setName("");
        setCommand("");
        await reload();
      } else {
        setAddError(appErrorText(res.error));
      }
    } finally {
      setAdding(false);
    }
  }

  async function handleRemove(agent: CustomHarness) {
    setRemoving(null);
    const res = await commands.removeCustomHarness(agent.name);
    if (res.status === "ok") {
      await reload();
    } else {
      setListError(appErrorText(res.error));
    }
  }

  return (
    <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-4">
      <div>
        <h2 className="text-sm font-semibold text-white">Coding agents</h2>
        <p className="text-xs text-neutral-400 mt-0.5">
          Your own coding agents for Open in… on the Models screen, next to the
          ones found on this computer. A command runs in the opened folder with
          your access. Add only ones you trust.
        </p>
      </div>

      {listError && (
        <p role="alert" className="text-xs text-red-400">
          {listError}
        </p>
      )}

      {loaded && !listError && agents.length === 0 ? (
        <p className="text-xs text-neutral-500 italic">No coding agents of your own yet.</p>
      ) : (
        <ul className="space-y-2">
          {agents.map((agent) => (
            <li
              key={agent.name}
              className="p-3 rounded-lg border border-neutral-800 bg-neutral-950 space-y-2"
            >
              <div className="flex items-center justify-between gap-3">
                <div className="text-xs font-semibold text-neutral-100">{agent.name}</div>
                <button
                  type="button"
                  aria-label={`Remove ${agent.name}`}
                  onClick={() => setRemoving(agent)}
                  className="px-2.5 py-1 rounded-lg border border-neutral-800 bg-neutral-900 text-xs text-neutral-300 hover:border-red-900/80 hover:text-red-300 transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
                >
                  Remove
                </button>
              </div>
              <div className="font-mono text-xs text-neutral-400 [overflow-wrap:anywhere]">
                {agent.command}
              </div>
            </li>
          ))}
        </ul>
      )}

      <form onSubmit={(e) => void handleAdd(e)} className="space-y-3 pt-1">
        <div className="space-y-1">
          <label htmlFor={nameId} className="block text-xs font-medium text-neutral-200">
            Name
          </label>
          <input
            id={nameId}
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            spellCheck={false}
            autoComplete="off"
            className={`w-full max-w-xs ${inputClass}`}
          />
        </div>

        <div className="space-y-1">
          <label htmlFor={commandId} className="block text-xs font-medium text-neutral-200">
            Command
          </label>
          <input
            id={commandId}
            type="text"
            value={command}
            onChange={(e) => setCommand(e.target.value)}
            placeholder="aider --model openai/{model}"
            aria-describedby={commandHintId}
            spellCheck={false}
            autoComplete="off"
            className={`w-full font-mono ${inputClass}`}
          />
          <p id={commandHintId} className="text-xs text-neutral-400">
            What you would type in a terminal. {"{model}"} stands for the model&apos;s
            name. A.I.D.P points the usual address and key variables at Ollama on
            this computer, or for a cloud model at a relay that adds your key.
            Don&apos;t put keys in it: it is saved as plain text.
          </p>
        </div>

        {addError && (
          <p role="alert" className="text-xs text-red-400">
            {addError}
          </p>
        )}

        <button
          type="submit"
          disabled={adding}
          className="px-3 py-1.5 rounded-lg bg-accent text-white text-xs font-semibold hover:opacity-90 transition-opacity cursor-pointer disabled:opacity-60 disabled:cursor-default focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
        >
          Add
        </button>
      </form>

      {removing &&
        createPortal(
          <ConfirmDialog
            title={`Remove ${removing.name}?`}
            message="Open in… will no longer offer it."
            confirmLabel="Remove"
            onConfirm={() => void handleRemove(removing)}
            onCancel={() => setRemoving(null)}
          />,
          document.body,
        )}
    </div>
  );
}
