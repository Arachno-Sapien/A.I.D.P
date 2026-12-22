import { useEffect } from "react";
import { useWorkspaceStore } from "./store";

const BUTTON =
  "px-2 py-1 rounded text-[11px] bg-neutral-800 hover:bg-neutral-700 text-neutral-200 cursor-pointer";

const BOX_ID = "follow-instructions";

/** The answer's buttons give way to a tick box, so the keyboard goes there. */
async function answer(follow: boolean) {
  await useWorkspaceStore.getState().followInstructions(follow);
  // After React has drawn the box.
  setTimeout(() => document.getElementById(BOX_ID)?.focus());
}

/** The question about the folder's AGENTS.md, above the message box (decision 0046). */
export function ProjectInstructions() {
  const path = useWorkspaceStore((s) => s.info?.path);
  const found = useWorkspaceStore((s) => s.instructions);
  const error = useWorkspaceStore((s) => s.instructionsError);
  const rewritten = useWorkspaceStore((s) => s.instructionsRewritten);
  const { loadInstructions, openFile } = useWorkspaceStore.getState();

  // The file may have changed while the user was in another program.
  useEffect(() => {
    const load = () => void loadInstructions();
    load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [path, loadInstructions]);

  const asks = found?.state === "new" || found?.state === "changed";
  if (!error && !asks && found?.state !== "hidden") return null;

  return (
    <div
      role="group"
      aria-label="Project instructions"
      className="shrink-0 px-4 py-2 border-t border-neutral-800 bg-neutral-900/40 text-xs text-neutral-300 space-y-1.5 break-words"
    >
      {found && asks && (
        <>
          <p>
            {rewritten
              ? `${found.file} has changed again. Read it before you say yes.`
              : found.state === "changed"
              ? `${found.file} has changed since you said yes.`
              : `This folder has ${found.file === "AGENTS.md" ? "an" : "a"} ${found.file}: instructions for AI tools.`}
          </p>
          <div className="flex flex-wrap gap-1.5">
            <button type="button" className={BUTTON} onClick={() => void openFile(found.file)}>
              Read it
            </button>
            <button type="button" className={BUTTON} onClick={() => void answer(true)}>
              Follow
            </button>
            <button type="button" className={BUTTON} onClick={() => void answer(false)}>
              Don't follow
            </button>
          </div>
        </>
      )}
      {found?.state === "hidden" && (
        <p>{found.file} has hidden characters, so A.I.D.P won't follow it.</p>
      )}
      {error && (
        <p role="alert" className="text-red-400">
          {error}
        </p>
      )}
    </div>
  );
}

/** The answer already given, as a tick box in the AI panel's top row. */
export function FollowInstructions() {
  const found = useWorkspaceStore((s) => s.instructions);
  if (found?.state !== "followed" && found?.state !== "off") return null;
  return (
    <label className="flex items-center gap-1.5 text-xs select-none shrink-0 whitespace-nowrap text-neutral-300 cursor-pointer">
      <input
        id={BOX_ID}
        type="checkbox"
        checked={found.state === "followed"}
        onChange={(e) => void useWorkspaceStore.getState().followInstructions(e.target.checked)}
        className="rounded bg-neutral-800 border-neutral-700 text-neutral-100 focus:ring-0 focus:ring-offset-0 cursor-pointer"
      />
      <span className="font-medium">Follow {found.file}</span>
    </label>
  );
}
