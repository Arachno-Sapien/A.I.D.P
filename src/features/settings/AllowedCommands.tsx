import { useCallback, useEffect, useState } from "react";
import { commands, type AllowedCommand } from "../../lib/bindings";
import { appErrorText } from "../chat/appErrorText";
import { ANY_FOLDER, AnyFolderDialog } from "../workspace/AnyFolderDialog";

/** Commands the user chose to always allow, by folder (decisions 0030 and 0038). */
export function AllowedCommands() {
  const [items, setItems] = useState<AllowedCommand[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<AllowedCommand | null>(null);

  const load = useCallback(async () => {
    const res = await commands.listAllowedCommands();
    if (res.status === "ok") setItems(res.data);
    else setError(appErrorText(res.error));
  }, []);

  useEffect(() => void load(), [load]);

  /** Any folder covers the one it was allowed in, so that entry goes. */
  async function allowAnywhere(item: AllowedCommand) {
    const res = await commands.allowCommand(item.command, true);
    if (res.status !== "ok") {
      setError(appErrorText(res.error));
      return;
    }
    setError(null);
    await commands.removeAllowedCommand(item.folder, item.command);
    await load();
  }

  async function remove(item: AllowedCommand) {
    const res = await commands.removeAllowedCommand(item.folder, item.command);
    if (res.status === "ok") {
      setError(null);
      setItems((list) => list?.filter((i) => i !== item) ?? null);
    } else {
      setError(appErrorText(res.error));
    }
  }

  const folders = [...new Set((items ?? []).map((i) => i.folder))];

  return (
    <div className="app-raised p-5 rounded-xl bg-neutral-900 border border-neutral-800 space-y-4">
      <div>
        <h2 className="text-sm font-semibold text-white">Commands that run without asking</h2>
        <p className="text-xs text-neutral-400 mt-0.5">
          Commands you chose to always allow. Each one runs only when the
          agent asks for exactly that command, and only in its folder unless
          you allow it in any folder.
        </p>
      </div>

      {error && (
        <p role="alert" className="text-xs text-red-400">
          {error}
        </p>
      )}

      {items && items.length === 0 && (
        <p className="text-xs text-neutral-500 italic">No commands are always allowed.</p>
      )}

      {folders.map((folder) => (
        <div key={folder} className="space-y-1.5">
          {folder === ANY_FOLDER ? (
            <div className="text-xs text-neutral-300 font-semibold">Any folder</div>
          ) : (
            <div className="text-xs text-neutral-400 font-mono break-all">{folder}</div>
          )}
          <ul className="space-y-1">
            {(items ?? [])
              .filter((i) => i.folder === folder)
              .map((item) => (
                <li
                  key={item.command}
                  className="flex items-center justify-between gap-3 px-3 py-1.5 rounded bg-neutral-950 border border-neutral-800"
                >
                  {/* Breaks at spaces first, so a long command stays readable. */}
                  <code className="min-w-0 text-xs text-neutral-200 [overflow-wrap:anywhere]">
                    {item.command}
                  </code>
                  <span className="flex shrink-0 gap-1.5">
                    {folder !== ANY_FOLDER && (
                      <button
                        type="button"
                        aria-label={`Allow ${item.command} in any folder`}
                        onClick={() => setAsking(item)}
                        className="px-2 py-0.5 text-xs text-neutral-300 bg-neutral-800 hover:bg-neutral-700 rounded cursor-pointer"
                      >
                        Any folder
                      </button>
                    )}
                    <button
                      type="button"
                      aria-label={`Remove ${item.command} in ${folder === ANY_FOLDER ? "any folder" : folder}`}
                      onClick={() => void remove(item)}
                      className="px-2 py-0.5 text-xs text-neutral-300 bg-neutral-800 hover:bg-neutral-700 rounded cursor-pointer"
                    >
                      Remove
                    </button>
                  </span>
                </li>
              ))}
          </ul>
        </div>
      ))}

      {asking && (
        <AnyFolderDialog
          command={asking.command}
          onConfirm={() => {
            void allowAnywhere(asking);
            setAsking(null);
          }}
          onCancel={() => setAsking(null)}
        />
      )}
    </div>
  );
}
