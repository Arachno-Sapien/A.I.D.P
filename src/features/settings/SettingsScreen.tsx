import { useEffect, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { appErrorText } from "../chat/appErrorText";
import { parseModelKey, useModelsStore } from "../models/store";
import { stepZoom } from "./size";
import { useSettingsStore } from "./store";
import { AllowedCommands } from "./AllowedCommands";
import { CodingAgents } from "./CodingAgents";
import { OutsideTools } from "./OutsideTools";
import { THEMES } from "./themes";
import { useUpdatesStore } from "./updates";
import { commands, type KeepAlive, type TextSize, type Theme } from "../../lib/bindings";

/** System first, then every theme in the table, each with its three colours. */
const THEME_OPTIONS: { id: Theme; label: string; swatch: string[] }[] = [
  {
    id: "system",
    label: "System",
    swatch: [THEMES.dark.swatch[0], THEMES.light.swatch[0], THEMES.dark.swatch[2]],
  },
  ...Object.entries(THEMES).map(([id, t]) => ({
    id: id as Theme,
    label: t.label,
    swatch: t.swatch,
  })),
];

const KEEP_ALIVE_OPTIONS: { id: KeepAlive; label: string }[] = [
  { id: "ollamaDefault", label: "Ollama default (5 minutes)" },
  { id: "fiveMinutes", label: "5 minutes" },
  { id: "thirtyMinutes", label: "30 minutes" },
  { id: "oneHour", label: "1 hour" },
  { id: "untilFreed", label: "Until Free memory is clicked" },
  { id: "afterEachReply", label: "Unload after each reply" },
];

const TEXT_SIZE_OPTIONS: { id: TextSize; label: string }[] = [
  { id: "small", label: "Small" },
  { id: "medium", label: "Default" },
  { id: "large", label: "Large" },
  { id: "extraLarge", label: "Extra large" },
];

const ZOOM_BUTTON =
  "px-3 py-1.5 rounded-lg border border-neutral-800 bg-neutral-950 text-neutral-200 hover:border-neutral-700 hover:text-white transition-colors cursor-pointer aria-disabled:opacity-60 aria-disabled:cursor-default focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none";

/** Font size (text only) and zoom (everything). */
function Size() {
  const { textSize, zoom, setTextSize, setZoom } = useSettingsStore(
    useShallow((s) => ({
      textSize: s.textSize,
      zoom: s.zoom,
      setTextSize: s.setTextSize,
      setZoom: s.setZoom,
    })),
  );

  // Unchanged at the ends of the range, where the button is shown as off.
  const zoomIn = stepZoom(zoom, 1);
  const zoomOut = stepZoom(zoom, -1);
  const step = (next: number) => {
    if (next !== zoom) void setZoom(next);
  };

  return (
    <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
      <div>
        <h2 className="text-sm font-semibold text-white">Size</h2>
        <p className="text-xs text-neutral-400 mt-0.5">
          Font size changes the text only; zoom makes everything bigger or smaller.
        </p>
      </div>

      <div role="group" aria-label="Font size" className="flex flex-wrap items-center gap-2 text-xs">
        <span aria-hidden="true" className="text-neutral-300">
          Font size
        </span>
        {TEXT_SIZE_OPTIONS.map((t) => {
          const active = textSize === t.id;
          return (
            <button
              key={t.id}
              type="button"
              aria-pressed={active}
              onClick={() => void setTextSize(t.id)}
              className={`app-raised px-3 py-1.5 text-xs font-medium rounded-lg border transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none ${
                active
                  ? "bg-accent/15 text-neutral-50 border-accent font-semibold"
                  : "bg-neutral-950 text-neutral-300 border-neutral-800 hover:border-neutral-700 hover:text-white"
              }`}
            >
              {t.label}
            </button>
          );
        })}
      </div>

      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span aria-hidden="true" className="text-neutral-300">
          Zoom
        </span>
        <button
          type="button"
          aria-label="Zoom out"
          // Not disabled: that would drop the keyboard focus.
          aria-disabled={zoomOut === zoom}
          onClick={() => step(zoomOut)}
          className={ZOOM_BUTTON}
        >
          −
        </button>
        <output aria-label="Zoom" className="min-w-12 text-center text-neutral-200">
          {zoom}%
        </output>
        <button
          type="button"
          aria-label="Zoom in"
          aria-disabled={zoomIn === zoom}
          onClick={() => step(zoomIn)}
          className={ZOOM_BUTTON}
        >
          +
        </button>
        <button type="button" onClick={() => void setZoom(100)} className={ZOOM_BUTTON}>
          Reset
        </button>
      </div>

      <p className="text-xs text-neutral-400">
        Also: Ctrl (Cmd on a Mac) and + or −, Ctrl and the scroll wheel, or a two-finger pinch;
        Ctrl and 0 for 100%.
      </p>
    </div>
  );
}

/** As in Rust (instructions.rs), which refuses more. */
const INSTRUCTIONS_LIMIT = 4000;

/** The user's own instructions (decision 0046). */
function YourInstructions() {
  const saved = useSettingsStore((s) => s.customInstructions);
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const text = draft ?? saved;
  const length = [...text.trim()].length;

  const save = async () => {
    const failed = await useSettingsStore.getState().setCustomInstructions(text);
    setError(failed);
    // What was typed while it saved stays.
    if (!failed) setDraft((now) => (now === text ? null : now));
  };

  return (
    <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
      <div>
        <h2 id="your-instructions" className="text-sm font-semibold text-white">
          Your instructions
        </h2>
        <p className="text-xs text-neutral-400 mt-0.5">
          How you want models to answer and work. Added to every chat and task. Coding agents
          opened with Open in… don't get them.
        </p>
      </div>
      <textarea
        aria-labelledby="your-instructions"
        rows={4}
        value={text}
        onChange={(e) => setDraft(e.target.value)}
        className="w-full px-3 py-2 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-200 focus:outline-none focus:border-neutral-600"
      />
      <div className="flex flex-wrap items-center gap-3 text-xs">
        {draft !== null && draft.trim() !== saved && (
          <button
            type="button"
            onClick={() => void save()}
            className="px-3 py-1.5 rounded-lg border border-neutral-800 bg-neutral-950 text-neutral-200 hover:border-neutral-700 hover:text-white transition-colors cursor-pointer"
          >
            Save
          </button>
        )}
        {length > INSTRUCTIONS_LIMIT - 500 && (
          <span className="text-neutral-400">
            {length} of {INSTRUCTIONS_LIMIT} characters
          </span>
        )}
      </div>
      {error && (
        <p role="alert" className="text-xs text-red-400">
          {error}
        </p>
      )}
    </div>
  );
}

export function SettingsScreen() {
  const {
    theme,
    keepAlive,
    checkUpdatesAtStart,
    loaded,
    loadError,
    load,
    setTheme,
    setKeepAlive,
    setCheckUpdates,
  } = useSettingsStore();
  // Only what this screen shows, so pull progress doesn't re-render it.
  const { chatModels, selected } = useModelsStore(
    useShallow((s) => ({ chatModels: s.chatModels, selected: s.selected })),
  );
  const [defaultModelError, setDefaultModelError] = useState<string | null>(null);
  const {
    version,
    found,
    checking,
    upToDate,
    error: updateError,
    loadVersion,
    check,
  } = useUpdatesStore();

  useEffect(() => {
    if (!loaded) {
      void load();
    }
  }, [loaded, load]);

  useEffect(() => {
    if (version === null) {
      void loadVersion();
    }
  }, [version, loadVersion]);

  const selectedValue = selected
    ? `${selected.connectionId}:${selected.modelId}`
    : "";

  const cloudModels = chatModels.filter((m) => !m.isLocal);
  const localModels = chatModels.filter((m) => m.isLocal);
  const uniqueCloudConnectionIds = Array.from(
    new Set(cloudModels.map((m) => m.connectionId)),
  );

  return (
    <div className="app-shell flex-1 overflow-y-auto bg-neutral-950 text-neutral-100 p-8">
      <div className="max-w-2xl mx-auto space-y-8">
        <div>
          <h1 className="text-xl font-bold text-white tracking-tight">
            Settings
          </h1>
          <p className="text-xs text-neutral-400 mt-1">
            Manage your default model, appearance, and local runtime settings.
          </p>
        </div>

        {loadError && (
          <div className="p-3 rounded-lg bg-red-950/50 border border-red-900/60 text-xs text-red-300">
            {loadError}
          </div>
        )}

        {/* Section 1: Default model */}
        <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div>
            <h2 className="text-sm font-semibold text-white">Default model</h2>
            <p className="text-xs text-neutral-400 mt-0.5">
              Used when starting a new chat or workspace session.
            </p>
          </div>

          {chatModels.length === 0 ? (
            <p className="text-xs text-neutral-500 italic">
              No models available. Add a model on the Models screen.
            </p>
          ) : (
            <select
              aria-label="Default model"
              value={selectedValue}
              onChange={async (e) => {
                const parsed = parseModelKey(e.target.value);
                if (parsed) {
                  const res = await commands.setDefaultModel(
                    parsed.connectionId,
                    parsed.modelId,
                  );
                  setDefaultModelError(
                    res.status === "error" ? appErrorText(res.error) : null,
                  );
                  await useModelsStore.getState().refresh();
                }
              }}
              className="w-full max-w-sm px-3 py-1.5 bg-neutral-950 border border-neutral-800 rounded-lg text-xs text-neutral-200 focus:outline-none focus:border-neutral-600 cursor-pointer"
            >
              {uniqueCloudConnectionIds.map((connId) => {
                const groupModels = cloudModels.filter(
                  (m) => m.connectionId === connId,
                );
                const label = groupModels[0]?.connectionLabel ?? "";
                return (
                  <optgroup key={connId} label={label}>
                    {groupModels.map((m) => (
                      <option
                        key={`${m.connectionId}:${m.modelId}`}
                        value={`${m.connectionId}:${m.modelId}`}
                      >
                        {m.displayName}
                      </option>
                    ))}
                  </optgroup>
                );
              })}
              {localModels.length > 0 && (
                <optgroup label="Local · Ollama">
                  {localModels.map((m) => (
                    <option
                      key={`${m.connectionId}:${m.modelId}`}
                      value={`${m.connectionId}:${m.modelId}`}
                    >
                      {m.displayName}
                    </option>
                  ))}
                </optgroup>
              )}
            </select>
          )}
          {defaultModelError && (
            <p role="alert" className="text-xs text-red-400">
              {defaultModelError}
            </p>
          )}
        </div>

        <YourInstructions />

        {/* Section 2: Theme */}
        <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div>
            <h2 className="text-sm font-semibold text-white">Theme</h2>
            <p className="text-xs text-neutral-400 mt-0.5">
              Choose the interface appearance.
            </p>
          </div>

          <div role="group" aria-label="Theme" className="flex flex-wrap items-center gap-2">
            {THEME_OPTIONS.map((t) => {
              const active = theme === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  aria-pressed={active}
                  onClick={() => void setTheme(t.id)}
                  className={`app-raised flex items-center gap-2 px-3 py-1.5 text-xs font-medium rounded-lg border transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none ${
                    active
                      ? "bg-accent/15 text-neutral-50 border-accent font-semibold"
                      : "bg-neutral-950 text-neutral-300 border-neutral-800 hover:border-neutral-700 hover:text-white"
                  }`}
                >
                  <span aria-hidden="true" className="flex">
                    {t.swatch.map((colour, i) => (
                      <span
                        key={i}
                        className="h-3 w-3 rounded-full border border-neutral-500/40 -ml-1 first:ml-0"
                        style={{ background: colour }}
                      />
                    ))}
                  </span>
                  {t.label}
                </button>
              );
            })}
          </div>
        </div>

        <Size />

        {/* Section 3: Keep local models loaded */}
        <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div>
            <h2 className="text-sm font-semibold text-white">
              Keep local models loaded
            </h2>
            <p className="text-xs text-neutral-400 mt-0.5">
              Longer answers faster; shorter frees memory sooner.
            </p>
          </div>

          <div
            role="group"
            aria-label="Keep local models loaded"
            className="grid grid-cols-1 sm:grid-cols-2 gap-2"
          >
            {KEEP_ALIVE_OPTIONS.map((k) => {
              const active = keepAlive === k.id;
              return (
                <button
                  key={k.id}
                  type="button"
                  aria-pressed={active}
                  onClick={() => void setKeepAlive(k.id)}
                  className={`p-2.5 rounded-lg border text-left text-xs transition-colors cursor-pointer flex items-center justify-between ${
                    active
                      ? "bg-neutral-800/80 border-neutral-600 text-white font-medium"
                      : "bg-neutral-950 border-neutral-800/80 text-neutral-300 hover:border-neutral-700 hover:text-white"
                  }`}
                >
                  <span>{k.label}</span>
                  {active && (
                    <span
                      aria-hidden="true"
                      className="text-3xs text-neutral-400 font-mono"
                    >
                      ✓
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        {/* Section 4: Outside tools (MCP) */}
        <OutsideTools />
        <CodingAgents />

        {/* Section 5: Commands the user chose to always allow */}
        <AllowedCommands />

        {/* Section 6: Updates, last */}
        <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-3">
          <div>
            <h2 className="text-sm font-semibold text-white">Updates</h2>
            <p className="text-xs text-neutral-400 mt-0.5">
              Updates come from GitHub Releases and are checked against the
              app's signing key before they install. Nothing installs until you
              click Install.
            </p>
          </div>

          <p className="text-xs text-neutral-300">
            <span>Version {version ?? "…"}</span>
          </p>

          <label className="flex items-center gap-2 text-xs text-neutral-300 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={checkUpdatesAtStart}
              onChange={(e) => void setCheckUpdates(e.target.checked)}
              className="rounded bg-neutral-800 border-neutral-700 cursor-pointer"
            />
            Check for updates at start
          </label>

          <div className="flex items-center gap-3 text-xs">
            <button
              type="button"
              disabled={checking}
              onClick={() => void check(false)}
              className="px-3 py-1.5 rounded-lg border border-neutral-800 bg-neutral-950 text-neutral-200 hover:border-neutral-700 hover:text-white transition-colors cursor-pointer disabled:opacity-60 disabled:cursor-default"
            >
              {checking ? "Checking…" : "Check for updates"}
            </button>
            {upToDate && <span className="text-neutral-400">You're up to date.</span>}
            {found && (
              <span className="text-neutral-300">
                Version {found.version} is available; install it from the bar at
                the top.
              </span>
            )}
            {updateError && <span className="text-red-400">{updateError}</span>}
          </div>
        </div>
      </div>
    </div>
  );
}

