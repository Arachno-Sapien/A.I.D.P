import { useState } from "react";
import { commands, type LocalApp } from "../../lib/bindings";
import { appErrorText } from "../chat/appErrorText";

const LABELS: Record<LocalApp, string> = { lmStudio: "LM Studio", jan: "Jan" };

/** LM Studio or Jan installed here with its local server off (decision 0035). */
export function StoppedApps({ apps, onChanged }: { apps: LocalApp[]; onChanged: () => void }) {
  return (
    <>
      {apps.map((app) => (
        <StoppedApp key={app} app={app} onChanged={onChanged} />
      ))}
    </>
  );
}

function StoppedApp({ app, onChanged }: { app: LocalApp; onChanged: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Jan can only start its server itself, so opening it is half the job.
  const [opened, setOpened] = useState(false);
  const label = LABELS[app];
  const isJan = app === "jan";

  const start = async () => {
    setBusy(true);
    setError(null);
    const res = await commands.startLocalApp(app);
    setBusy(false);
    if (res.status === "error") {
      setError(appErrorText(res.error));
    } else if (isJan) {
      setOpened(true);
    } else {
      onChanged();
    }
  };

  const button =
    "px-3 py-1.5 bg-neutral-100 hover:bg-white disabled:bg-neutral-800 disabled:text-neutral-500 text-neutral-900 text-xs font-semibold rounded-lg transition-colors cursor-pointer disabled:cursor-not-allowed";

  return (
    <div className="bg-neutral-900 border border-neutral-800 rounded-xl p-5 space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-sm font-semibold text-white">{label}</h2>
        <span className="text-[11px] px-2 py-0.5 rounded bg-neutral-800 text-amber-400">Stopped</span>
      </div>
      <p className="text-xs text-neutral-400">{label} is installed but its local server isn't running.</p>
      {opened && (
        <p className="text-xs text-neutral-300">
          In Jan, open Settings → Local API Server and click Start Server. Turn on Enable on startup there to
          have it start with Jan.
        </p>
      )}
      <div className="flex gap-2">
        <button type="button" onClick={() => void start()} disabled={busy} className={button}>
          {isJan ? "Open Jan" : busy ? "Starting…" : "Start"}
        </button>
        {opened && (
          <button type="button" onClick={onChanged} className={button}>
            Check again
          </button>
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
