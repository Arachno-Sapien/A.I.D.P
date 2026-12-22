import { useState } from "react";
import { createPortal } from "react-dom";
import type { Harness } from "../../lib/bindings";
import { TreeMenu } from "../workspace/TreeMenu";
import { type CloudModel, harnessLabel, useWorkspaceStore } from "../workspace/store";

export interface OpenInProps {
  model: string;
  /** The agents to offer. With none there is no button. */
  harnesses: Harness[];
  /** For a connection's model; left out for an Ollama one. */
  cloud?: CloudModel;
  /** Shows the Workspace screen, where the agent opens. */
  onOpenWorkspace?: () => void;
}

/** The Open in… button and its menu of coding agents. */
export function OpenIn({ model, harnesses, cloud, onOpenWorkspace }: OpenInProps) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  if (harnesses.length === 0) return null;
  return (
    <>
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        aria-label={`Open ${model} in a coding agent`}
        onClick={(e) => {
          // The menu gives focus back to this; not every WebView focuses on click.
          e.currentTarget.focus();
          const box = e.currentTarget.getBoundingClientRect();
          setMenu({ x: box.left, y: box.bottom + 4 });
        }}
        className="px-2 py-0.5 rounded bg-neutral-800 hover:bg-neutral-700 text-neutral-300 hover:text-white text-xs transition-colors cursor-pointer"
      >
        Open in…
      </button>
      {menu &&
        createPortal(
          <TreeMenu
            x={menu.x}
            y={menu.y}
            label={`Open ${model} in`}
            items={harnesses.map((harness) => ({
              label: harnessLabel(harness),
              onSelect: () => {
                useWorkspaceStore.getState().launchHarness(harness, model, cloud);
                onOpenWorkspace?.();
              },
            }))}
            onClose={() => setMenu(null)}
          />,
          document.body,
        )}
    </>
  );
}
