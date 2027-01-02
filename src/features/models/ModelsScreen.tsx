import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { commands, type Harness, type LocalServer, type ModelInfo } from "../../lib/bindings";
import { appErrorText } from "../chat/appErrorText";
import { AddConnectionDialog } from "./AddConnectionDialog";
import { useModalFocus } from "../workspace/useModalFocus";
import { ChooseModels, type ChooseModelsProps } from "./ChooseModels";
import { EffortSelect } from "./EffortSelect";
import { LocalPanel } from "./LocalPanel";
import { OpenIn } from "./OpenIn";
import { StoppedApps } from "./StoppedApps";
import { useModelsStore } from "./store";

export interface ModelsScreenProps {
  onAddClick?: () => void;
  startAdding?: boolean;
  onAddFinished?: () => void;
  onOpenWorkspace?: () => void;
}

export function ModelsScreen({
  onAddClick,
  startAdding = false,
  onAddFinished,
  onOpenWorkspace,
}: ModelsScreenProps) {
  // Only what this screen shows, so pull progress (LocalPanel's job) doesn't re-render it.
  const { connections, chatModels, loadError, foundServers: found, stoppedApps: stopped } = useModelsStore(
    useShallow((s) => ({
      connections: s.connections,
      chatModels: s.chatModels,
      loadError: s.loadError,
      foundServers: s.foundServers,
      stoppedApps: s.stoppedApps,
    })),
  );
  const refresh = () => useModelsStore.getState().refresh();
  const setEffort = useModelsStore.getState().setEffort;
  const cloudConnections = connections.filter((c) => c.kind !== "ollama");
  const [internalAdding, setInternalAdding] = useState(false);
  const [testingId, setTestingId] = useState<number | null>(null);
  const [testResult, setTestResult] = useState<{
    id: number;
    text: string;
    isError: boolean;
  } | null>(null);

  const [replacingId, setReplacingId] = useState<number | null>(null);
  const [newKey, setNewKey] = useState("");
  const [replacingError, setReplacingError] = useState<string | null>(null);
  const [replacingSaving, setReplacingSaving] = useState(false);

  const [deletingId, setDeletingId] = useState<number | null>(null);

  const [chooseModelsTarget, setChooseModelsTarget] = useState<{
    connectionId: number;
    available: ModelInfo[];
    initialSelected?: string[];
  } | null>(null);

  const isAddingOpen = startAdding || internalAdding;

  // Looked for at app start too, so the cards are there at once; again on open and
  // after every add, so a server just added stops being offered.
  const [addingFound, setAddingFound] = useState<LocalServer | null>(null);
  const detect = () => useModelsStore.getState().detectLocal();
  useEffect(() => {
    void detect();
  }, []);

  // The coding agents for Open in…. With none found, or the look failing, there is
  // simply no button.
  const [harnesses, setHarnesses] = useState<Harness[]>([]);
  useEffect(() => {
    void commands.installedHarnesses().then(
      (res) => setHarnesses(res.status === "ok" ? res.data : []),
      () => setHarnesses([]),
    );
  }, []);

  const handleCloseFound = () => {
    setAddingFound(null);
    void refresh();
    void detect();
  };

  const handleOpenAdd = () => {
    if (onAddClick) {
      onAddClick();
    } else {
      setInternalAdding(true);
    }
  };

  const handleCloseAdd = () => {
    setInternalAdding(false);
    onAddFinished?.();
    // The connection may already be saved (Cancel on Choose models), so show it.
    void refresh();
    void detect();
  };

  const handleTest = async (id: number) => {
    setTestingId(id);
    setTestResult(null);

    const res = await commands.testConnection(id);
    // Another card's Test may have started meanwhile; leave its state alone.
    setTestingId((cur) => (cur === id ? null : cur));

    if (res.status === "ok") {
      setTestResult({ id, text: "Working", isError: false });
    } else {
      setTestResult({
        id,
        text: appErrorText(res.error),
        isError: true,
      });
    }

    await refresh();
  };

  const handleReplaceKey = async (id: number) => {
    if (!newKey.trim() || replacingSaving) return;

    setReplacingSaving(true);
    setReplacingError(null);

    const res = await commands.replaceKey(id, newKey.trim());
    setReplacingSaving(false);

    if (res.status === "error") {
      setReplacingError(appErrorText(res.error));
    } else {
      setNewKey("");
      setReplacingId(null);
      // The new key was tested before it was saved, so an old failure no longer applies.
      setTestResult((cur) => (cur?.id === id ? null : cur));
      await refresh();
    }
  };

  const handleConfirmDelete = async (id: number) => {
    const res = await commands.deleteConnection(id);
    setDeletingId(null);
    if (res.status === "error") {
      setTestResult({
        id,
        text: appErrorText(res.error),
        isError: true,
      });
      return;
    }
    await refresh();
  };

  const handleVision = async (id: number, modelId: string, value: string) => {
    const supports = value === "yes" ? true : value === "no" ? false : null;
    const res = await commands.setModelVision(id, modelId, supports);
    if (res.status === "error") {
      setTestResult({ id, text: appErrorText(res.error), isError: true });
    }
    await refresh();
  };

  const handleOpenChooseModels = async (id: number) => {
    setTestResult(null);
    const res = await commands.availableModels(id);
    if (res.status === "ok") {
      const currentPicks = chatModels
        .filter((m) => m.connectionId === id)
        .map((m) => m.modelId);
      setChooseModelsTarget({
        connectionId: id,
        available: res.data,
        initialSelected: currentPicks,
      });
    } else {
      setTestResult({
        id,
        text: appErrorText(res.error),
        isError: true,
      });
    }
  };

  return (
    <div className="app-shell flex-1 flex flex-col h-full bg-neutral-950 text-neutral-100 overflow-y-auto p-6 max-w-5xl mx-auto w-full">
      <div className="flex items-center justify-between pb-6 border-b border-neutral-800 mb-6">
        <div>
          <h1 className="text-xl font-semibold text-white">Models</h1>
          <p className="text-xs text-neutral-400 mt-1">
            Manage your AI model connections and select models to use in chat.
          </p>
        </div>
        <button
          type="button"
          onClick={handleOpenAdd}
          className="px-4 py-2 text-xs font-semibold text-neutral-900 bg-neutral-100 hover:bg-white rounded-lg transition-colors cursor-pointer"
        >
          Add a model
        </button>
      </div>

      {/* A banner, not a replacement: the Ollama panel and any loaded cards stay usable. */}
      {loadError && (
        <div role="alert" className="mb-6 bg-neutral-900 border border-red-900/60 rounded-xl p-4">
          <h2 className="text-sm font-semibold text-red-200 mb-1">
            Unable to load connections
          </h2>
          <p className="text-xs text-red-400">{loadError}</p>
        </div>
      )}
        <div className="space-y-6">
          {found.length > 0 && (
            <div className="app-raised bg-neutral-900 border border-neutral-800 rounded-xl p-4 space-y-2">
              <h2 className="text-sm font-semibold text-white">Running on this computer</h2>
              <ul className="space-y-2">
                {found.map((s) => (
                  <li key={s.baseUrl} className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0 text-xs">
                      <span className="font-medium text-neutral-100">{s.label}</span>
                      <span className="text-neutral-400 font-mono"> · {s.baseUrl}</span>
                      <span className="text-neutral-400">
                        {" · "}
                        {s.needsKey
                          ? "needs the key set in its server settings"
                          : `${s.models} model${s.models === 1 ? "" : "s"}`}
                      </span>
                    </div>
                    <button
                      type="button"
                      aria-label={`Add ${s.label}`}
                      onClick={() => setAddingFound(s)}
                      className="shrink-0 px-3 py-1.5 text-xs font-semibold text-neutral-900 bg-neutral-100 hover:bg-white rounded-lg transition-colors cursor-pointer"
                    >
                      Add
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          )}

          <StoppedApps apps={stopped} onChanged={() => void detect()} />

          <LocalPanel onOpenWorkspace={onOpenWorkspace} harnesses={harnesses} />

          {cloudConnections.length === 0 && !loadError ? (
            <div className="flex-1 flex flex-col items-center justify-center py-12 text-center bg-neutral-900/40 border border-neutral-800 rounded-xl">
              <div className="text-neutral-400 text-sm font-medium mb-3">
                No cloud models yet
              </div>
              <button
                type="button"
                onClick={handleOpenAdd}
                className="px-4 py-2 text-xs font-semibold text-neutral-900 bg-neutral-100 hover:bg-white rounded-lg transition-colors cursor-pointer"
              >
                Add a model
              </button>
            </div>
          ) : (
            <div className="space-y-4">
              {cloudConnections.map((c) => {
            // A local server added without a key (decision 0034) has an empty hint.
            const maskedKey = c.keyHint ? `••••••••${c.keyHint}` : "No key";

            let testStatusText = "Never tested";
            if (c.lastTestedAt != null) {
              const formattedDate = new Date(
                c.lastTestedAt * 1000,
              ).toLocaleString();
              testStatusText = c.lastTestOk
                ? `Working · ${formattedDate}`
                : `Failed · ${formattedDate}`;
            }

            return (
              <div
                key={c.id}
                className="app-raised bg-neutral-900 border border-neutral-800 rounded-xl p-5 shadow-xs space-y-3"
              >
                <div className="flex items-start justify-between">
                  <div>
                    <h2 className="text-base font-semibold text-white flex items-center gap-2">
                      {c.label}
                      <span className="text-xs font-normal text-neutral-400 bg-neutral-800 px-2 py-0.5 rounded">
                        {c.kind === "anthropic" ? "Anthropic" : "OpenAI-compatible"}
                      </span>
                    </h2>
                    <div className="text-xs text-neutral-400 font-mono mt-1">
                      {c.baseUrl}
                    </div>
                  </div>
                  <div className="text-right text-xs">
                    <div className="font-mono text-neutral-300">{maskedKey}</div>
                    <div
                      className={`mt-1 ${
                        c.lastTestOk === true
                          ? "text-emerald-400"
                          : c.lastTestOk === false
                          ? "text-red-400"
                          : "text-neutral-500"
                      }`}
                    >
                      {testStatusText}
                    </div>
                  </div>
                </div>

                {testResult?.id === c.id && (
                  <div
                    className={`text-xs p-2.5 rounded-lg border ${
                      testResult.isError
                        ? "bg-red-950/60 border-red-800 text-red-200"
                        : "bg-emerald-950/60 border-emerald-800 text-emerald-200"
                    }`}
                  >
                    {testResult.text}
                  </div>
                )}

                {/* Inline Replace Key */}
                {replacingId === c.id && (
                  <div className="bg-neutral-950 border border-neutral-800 rounded-lg p-3 space-y-2">
                    <div className="text-xs font-medium text-neutral-300">
                      Replace API key
                    </div>
                    <input
                      type="password"
                      value={newKey}
                      onChange={(e) => setNewKey(e.target.value)}
                      placeholder="New API key (sk-...)"
                      className="w-full bg-neutral-900 border border-neutral-800 rounded px-2.5 py-1.5 text-xs text-neutral-100 focus:outline-none focus:border-neutral-700"
                    />
                    {replacingError && (
                      <div className="text-xs text-red-400">
                        {replacingError}
                      </div>
                    )}
                    <div className="flex gap-2 justify-end">
                      <button
                        type="button"
                        onClick={() => {
                          setReplacingId(null);
                          setNewKey("");
                          setReplacingError(null);
                        }}
                        className="px-2.5 py-1 text-xs text-neutral-300 bg-neutral-800 rounded hover:bg-neutral-700 cursor-pointer"
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        disabled={replacingSaving || !newKey.trim()}
                        onClick={() => handleReplaceKey(c.id)}
                        className="px-2.5 py-1 text-xs font-semibold text-neutral-900 bg-neutral-100 rounded hover:bg-white disabled:opacity-50 cursor-pointer"
                      >
                        {replacingSaving ? "Saving..." : "Save"}
                      </button>
                    </div>
                  </div>
                )}

                {/* Inline Delete Confirmation */}
                {deletingId === c.id && (
                  <div className="bg-neutral-950 border border-red-900/60 rounded-lg p-3 flex items-center justify-between">
                    <div className="text-xs text-neutral-200 mr-3">
                      <span>Delete this connection and its key?</span>
                      {c.keyHint && (
                        <p className="text-neutral-400 mt-1">
                          A coding agent already open on it can still use the key until you close its tab.
                        </p>
                      )}
                    </div>
                    <div className="flex gap-2 shrink-0">
                      <button
                        type="button"
                        onClick={() => setDeletingId(null)}
                        className="px-2.5 py-1 text-xs text-neutral-300 bg-neutral-800 rounded hover:bg-neutral-700 cursor-pointer"
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        aria-label="Confirm delete"
                        onClick={() => handleConfirmDelete(c.id)}
                        className="px-2.5 py-1 text-xs font-semibold text-white bg-red-600 rounded hover:bg-red-500 cursor-pointer"
                      >
                        Delete
                      </button>
                    </div>
                  </div>
                )}

                {/* Chosen models: the user says which ones read images (decision 0031) */}
                {chatModels.some((m) => m.connectionId === c.id) && (
                  <div className="space-y-1.5">
                    <div className="text-xs text-neutral-500">
                      Screenshots and images go only to models set to Yes.
                    </div>
                    <ul className="space-y-1">
                      {chatModels
                        .filter((m) => m.connectionId === c.id)
                        .map((m) => (
                          <li
                            key={m.modelId}
                            className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-xs"
                          >
                            <span className="text-neutral-300 truncate min-w-0" title={m.modelId}>
                              {m.displayName}
                            </span>
                            <label className="flex items-center gap-2 text-neutral-400 shrink-0">
                              Reads images
                              <select
                                aria-label={`${m.displayName} reads images`}
                                value={
                                  m.supportsVision === true
                                    ? "yes"
                                    : m.supportsVision === false
                                    ? "no"
                                    : "unknown"
                                }
                                onChange={(e) => handleVision(c.id, m.modelId, e.target.value)}
                                className="bg-neutral-950 border border-neutral-800 rounded px-1.5 py-0.5 text-neutral-200 cursor-pointer"
                              >
                                <option value="unknown">Not sure</option>
                                <option value="yes">Yes</option>
                                <option value="no">No</option>
                              </select>
                            </label>
                            <EffortSelect
                              model={m}
                              onChange={(e) =>
                                void setEffort(m, e).then((err) =>
                                  err && setTestResult({ id: c.id, text: err, isError: true }),
                                )
                              }
                            />
                            {m.supportsTools !== false && (
                              <OpenIn
                                model={m.modelId}
                                harnesses={harnesses.filter(
                                  // Anthropic has nothing Codex can talk to.
                                  (h) => h !== "codex" || c.kind !== "anthropic",
                                )}
                                cloud={{ connectionId: c.id, billedTo: c.keyHint ? c.label : null }}
                                onOpenWorkspace={onOpenWorkspace}
                              />
                            )}
                          </li>
                        ))}
                    </ul>
                  </div>
                )}

                {/* Actions Bar */}
                <div className="flex items-center gap-2 pt-2 border-t border-neutral-800/80">
                  <button
                    type="button"
                    disabled={testingId === c.id}
                    onClick={() => handleTest(c.id)}
                    className="px-3 py-1.5 text-xs font-medium bg-neutral-800 hover:bg-neutral-700 text-neutral-200 rounded-lg transition-colors cursor-pointer disabled:opacity-50"
                  >
                    {testingId === c.id ? "Testing..." : "Test"}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setReplacingId(replacingId === c.id ? null : c.id);
                      setNewKey("");
                      setReplacingError(null);
                    }}
                    className="px-3 py-1.5 text-xs font-medium bg-neutral-800 hover:bg-neutral-700 text-neutral-200 rounded-lg transition-colors cursor-pointer"
                  >
                    {c.keyHint ? "Replace key" : "Add a key"}
                  </button>
                  <button
                    type="button"
                    onClick={() => handleOpenChooseModels(c.id)}
                    className="px-3 py-1.5 text-xs font-medium bg-neutral-800 hover:bg-neutral-700 text-neutral-200 rounded-lg transition-colors cursor-pointer"
                  >
                    Choose models
                  </button>
                  <button
                    type="button"
                    onClick={() => setDeletingId(deletingId === c.id ? null : c.id)}
                    className="px-3 py-1.5 text-xs font-medium text-red-400 hover:text-red-300 bg-neutral-800/60 hover:bg-neutral-800 rounded-lg transition-colors cursor-pointer ml-auto"
                  >
                    Delete
                  </button>
                </div>
              </div>
            );
          })}
            </div>
          )}
        </div>

      {/* Add Connection Dialog */}
      {isAddingOpen && <AddConnectionDialog onClose={handleCloseAdd} />}
      {addingFound && (
        <AddConnectionDialog
          onClose={handleCloseFound}
          initial={{ preset: addingFound.preset, baseUrl: addingFound.baseUrl }}
        />
      )}

      {/* Choose Models Modal */}
      {chooseModelsTarget && (
        <ChooseModelsDialog
          connectionId={chooseModelsTarget.connectionId}
          available={chooseModelsTarget.available}
          initialSelected={chooseModelsTarget.initialSelected}
          onSave={() => setChooseModelsTarget(null)}
          onCancel={() => setChooseModelsTarget(null)}
        />
      )}
    </div>
  );
}

/** Its own component so the focus handling starts and ends with the dialog. */
function ChooseModelsDialog(props: ChooseModelsProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  const firstRef = useRef<HTMLElement | null>(null);
  useModalFocus(panelRef, firstRef, props.onCancel);

  return (
    <div
      role="dialog"
      aria-label="Choose models"
      className="fixed inset-0 z-50 flex overflow-y-auto p-4 bg-black/60 backdrop-blur-xs"
    >
      <div
        ref={panelRef}
        className="app-raised m-auto w-full max-w-lg bg-neutral-900 border border-neutral-800 rounded-xl p-6 shadow-2xl text-neutral-100"
      >
        <ChooseModels {...props} firstRef={firstRef} />
      </div>
    </div>
  );
}
