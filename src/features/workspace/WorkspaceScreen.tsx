import React, { Suspense, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useShallow } from "zustand/react/shallow";
import { FolderX, MessagesSquare, PanelLeft, RotateCw, SquareTerminal } from "lucide-react";
import type { DirEntry } from "../../lib/bindings";
import { AiPanel } from "./AiPanel";
import { useWorkspaceChatStore } from "./chatStore";
import { ConfirmDialog } from "./ConfirmDialog";
import { DiffView } from "./DiffView";
import { EditorPane } from "./EditorPane";
import { FileTree } from "./FileTree";
import { NewEntry, type Kind } from "./NewEntry";
import { TreeMenu, type MenuItem } from "./TreeMenu";
import { Splitter } from "./Splitter";
import { harnessLabel, maxTerminalHeight, useWorkspaceStore } from "./store";
import { awaitsAnswer } from "./ToolStepView";

const LazyTerminalPanel = React.lazy(() => import("./TerminalPanel"));

const FILES_WIDTH = 280;
const FILES_MIN = 160;
const AI_WIDTH = 380;
const AI_MIN = 280;
/** Dragging a panel never leaves the editor narrower than this. */
const EDITOR_MIN = 200;

const toggleClass = (on: boolean) =>
  `text-xs px-2 py-1 rounded transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none ${
    on
      ? "bg-neutral-800 text-neutral-100"
      : "text-neutral-400 hover:text-neutral-200 hover:bg-neutral-800"
  }`;

/** `src/app/main.ts` → `src/app`; a file at the top → "". */
const parentOf = (path: string) => path.slice(0, Math.max(path.lastIndexOf("/"), 0));

/** What the system calls the place deleted files go. */
const BIN = /Windows/i.test(navigator.userAgent) ? "Recycle Bin" : "Trash";

/** New items made from an entry's menu go in it (a folder) or beside it (a file). */
const folderFor = (entry: DirEntry | null) =>
  entry ? (entry.isDir ? entry.path : parentOf(entry.path)) : "";

/** The last part of a Windows or Unix path: `C:\code\app` → `app`. */
const folderName = (path: string) =>
  path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export interface WorkspaceScreenProps {
  /** Whether the workspace is the screen shown; its shortcuts act only then. */
  active?: boolean;
}

export function WorkspaceScreen({ active = true }: WorkspaceScreenProps) {
  // Not the whole store: it also holds the editor's selection, which changes
  // on every move of the cursor and would flatten the file tree again each time.
  const { info, recent, children, expanded, error, proposal, reviewDiff } = useWorkspaceStore(
    useShallow((s) => ({
      info: s.info,
      recent: s.recent,
      children: s.children,
      expanded: s.expanded,
      error: s.error,
      proposal: s.proposal,
      reviewDiff: s.reviewDiff,
    })),
  );
  const {
    loadRecent,
    openFolder,
    openRecent,
    closeFolder,
    toggleDir,
    refreshTree,
    create,
    move,
    remove,
    blocked,
    clearError,
    openFile,
  } = useWorkspaceStore.getState();

  // Where New file and New folder start: the folder last clicked, or the folder
  // of the file last opened. Another workspace starts at its top, so a path
  // from the old one can't make folders in the new one.
  const [here, setHere] = useState("");
  const [newAt, setNewAt] = useState<{ kind: Kind; folder: string } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ entry: DirEntry | null; x: number; y: number } | null>(null);
  const [deleting, setDeleting] = useState<DirEntry | null>(null);
  useEffect(() => {
    setHere("");
    setNewAt(null);
    setRenaming(null);
    setMenu(null);
    setDeleting(null);
  }, [info?.path]);

  /** A refused rename, move or delete shows in the error bar. */
  const report = (message: string | null) => {
    if (message) useWorkspaceStore.setState({ error: message });
  };
  const moveTo = async (from: string, folder: string, name: string) =>
    report(await move(from, folder ? `${folder}/${name}` : name));
  // Say why before asking or showing the rename box, not after.
  const startRename = (entry: DirEntry) => {
    const why = blocked(entry.path);
    if (why) report(why);
    else setRenaming(entry.path);
  };
  const startDelete = (entry: DirEntry) => {
    const why = blocked(entry.path);
    if (why) report(why);
    else setDeleting(entry);
  };

  const menuItems = (entry: DirEntry | null): MenuItem[] => {
    const folder = folderFor(entry);
    const items: MenuItem[] = [
      { label: "New file", onSelect: () => setNewAt({ kind: "file", folder }) },
      { label: "New folder", onSelect: () => setNewAt({ kind: "folder", folder }) },
    ];
    if (entry) {
      items.push(
        { label: "Rename", hint: "F2", onSelect: () => startRename(entry) },
        { label: "Delete", hint: "Del", onSelect: () => startDelete(entry) },
      );
    }
    return items;
  };

  const [terminalOpen, setTerminalOpen] = useState(false);
  // A server the agent starts (decision 0030) opens the terminal on its tab.
  const serversVersion = useWorkspaceStore((s) => s.serversVersion);
  const seenServers = useRef(serversVersion);
  useEffect(() => {
    if (serversVersion === seenServers.current) return;
    seenServers.current = serversVersion;
    if (useWorkspaceStore.getState().serverTab !== null) setTerminalOpen(true);
  }, [serversVersion]);
  // A coding agent chosen on the Models screen starts once a folder is open.
  const pendingHarness = useWorkspaceStore((s) => s.pendingHarness);
  // Once opened, the panel stays mounted, hidden, until the folder closes or
  // changes: unmounting would end the shell and what runs in it.
  const [terminalFolder, setTerminalFolder] = useState<string | null>(null);
  const folder = info?.path ?? null;
  const mountedFor = terminalOpen || terminalFolder === folder ? folder : null;
  if (mountedFor !== terminalFolder) setTerminalFolder(mountedFor);
  const [terminalHeight, setTerminalHeight] = useState<number>(240);
  const [filesOpen, setFilesOpen] = useState(true);
  const [aiOpen, setAiOpen] = useState(true);
  const [filesWidth, setFilesWidth] = useState(FILES_WIDTH);
  const [aiWidth, setAiWidth] = useState(AI_WIDTH);
  const columnsRef = useRef<HTMLDivElement>(null);

  // A command waiting for approval must be seen, so it brings the AI panel back.
  const awaiting = useWorkspaceChatStore((s) =>
    s.messages.some((m) =>
      m.parts?.some((p) => p.kind === "step" && awaitsAnswer(p.step)),
    ),
  );
  useEffect(() => {
    if (awaiting) setAiOpen(true);
  }, [awaiting]);

  useEffect(() => {
    if (!info || !pendingHarness) return;
    setTerminalOpen(true);
    // A coding agent needs room to work in. A waiting command keeps the AI panel.
    if (!awaiting) setAiOpen(false);
    setTerminalHeight((height) => Math.max(height, maxTerminalHeight()));
    useWorkspaceStore.getState().startPending();
  }, [info, pendingHarness, awaiting]);

  useEffect(() => {
    void loadRecent();
  }, [loadRecent]);

  useEffect(() => {
    if (!active) return;
    const onKeyDown = (e: KeyboardEvent) => {
      // A key the editor or terminal already handled is theirs.
      if (!(e.ctrlKey || e.metaKey) || e.defaultPrevented) return;
      if (e.key === "\\") {
        e.preventDefault();
        setTerminalOpen((open) => !open);
      } else if (e.key.toLowerCase() === "b" && !e.shiftKey) {
        e.preventDefault();
        if (e.altKey) setAiOpen((open) => !open);
        else setFilesOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active]);

  /** The widest a side panel may get beside the other open panel and the editor. */
  const widest = (other: number) => () =>
    (columnsRef.current?.clientWidth ?? 0) - other - EDITOR_MIN;

  if (!info) {
    // `recent` is newest first, so its head is the folder used last.
    const [last, ...older] = recent;
    return (
      <div className="app-shell flex-1 flex flex-col items-center justify-center-safe min-h-0 overflow-y-auto p-6 bg-neutral-950 text-neutral-100">
        <div className="max-w-md w-full bg-neutral-900 border border-neutral-800 rounded-xl p-8 shadow-xl text-center">
          <h2 className="text-base font-semibold text-white mb-2">
            No folder open
          </h2>
          <p className="text-xs text-neutral-400 mb-6">
            Open a folder to edit code and work with AI in your workspace.
          </p>
          {pendingHarness && (
            <div className="mb-4 p-3 rounded-lg border border-neutral-800 bg-neutral-950 text-xs text-neutral-200 flex items-center justify-between gap-3 text-left">
              <span>{`Open a folder to start ${harnessLabel(pendingHarness.harness)} on ${pendingHarness.model}.`}</span>
              <button
                type="button"
                onClick={() => useWorkspaceStore.getState().cancelHarness()}
                className="px-2 py-0.5 rounded bg-neutral-800 hover:bg-neutral-700 text-neutral-300 hover:text-white cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
              >
                Cancel
              </button>
            </div>
          )}
          {last && (
            <button
              type="button"
              title={last}
              onClick={() => void openRecent(last)}
              className="w-full mb-3 px-4 py-2 rounded-lg text-neutral-900 bg-neutral-100 hover:bg-white transition-colors cursor-pointer focus-visible:ring-2 focus-visible:ring-neutral-400 focus-visible:outline-none"
            >
              <span className="block text-xs font-semibold truncate">
                Continue in {folderName(last)}
              </span>
              <span className="block text-2xs font-mono text-neutral-700 truncate">
                {last}
              </span>
            </button>
          )}
          <button
            type="button"
            onClick={() => void openFolder()}
            className={`px-4 py-2 text-xs font-semibold rounded-lg transition-colors cursor-pointer focus-visible:ring-2 focus-visible:ring-neutral-400 focus-visible:outline-none ${
              last
                ? "text-neutral-200 border border-neutral-700 hover:bg-neutral-800"
                : "text-neutral-900 bg-neutral-100 hover:bg-white"
            }`}
          >
            Open folder
          </button>

          {older.length > 0 && (
            <div className="mt-8 text-left border-t border-neutral-800 pt-6">
              <h3 className="text-xs font-medium text-neutral-400 mb-3">
                Recent folders
              </h3>
              <ul className="space-y-1.5 text-xs">
                {older.map((path) => (
                  <li key={path}>
                    <button
                      type="button"
                      onClick={() => void openRecent(path)}
                      className="w-full text-left font-mono truncate px-2 py-1 rounded text-neutral-300 hover:text-white hover:bg-neutral-800 transition-colors cursor-pointer"
                    >
                      {path}
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          )}

          {error && (
            <div className="mt-4 p-2 rounded bg-red-950/60 border border-red-900/60 text-xs text-red-300">
              {error}
            </div>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="app-shell flex-1 flex flex-col h-full bg-neutral-950 text-neutral-100 overflow-hidden">
      {/* Top Workspace Bar */}
      <div className="app-surface flex items-center justify-between px-4 py-2 border-b border-neutral-800 bg-neutral-900/50 backdrop-blur select-none">
        <div className="flex items-center gap-2 truncate">
          <span className="font-semibold text-xs text-neutral-200 truncate">
            {info.name}
          </span>
          <span className="text-2xs font-mono text-neutral-500 truncate">
            {info.path}
          </span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            aria-label="Files"
            aria-pressed={filesOpen}
            title="Show or hide the file tree (Ctrl+B)"
            onClick={() => setFilesOpen((open) => !open)}
            className={toggleClass(filesOpen)}
          >
            <PanelLeft size={16} aria-hidden="true" />
          </button>
          <button
            type="button"
            aria-label="AI"
            aria-pressed={aiOpen}
            title="Show or hide the AI panel (Ctrl+Alt+B)"
            onClick={() => setAiOpen((open) => !open)}
            className={toggleClass(aiOpen)}
          >
            <MessagesSquare size={16} aria-hidden="true" />
          </button>
          <button
            type="button"
            aria-label="Terminal"
            aria-pressed={terminalOpen}
            title="Show or hide the terminal (Ctrl+\)"
            onClick={() => setTerminalOpen((open) => !open)}
            className={toggleClass(terminalOpen)}
          >
            <SquareTerminal size={16} aria-hidden="true" />
          </button>
          <button
            type="button"
            aria-label="Refresh"
            title="Refresh the file tree"
            onClick={() => void refreshTree()}
            className="text-xs text-neutral-400 hover:text-neutral-200 p-1 rounded hover:bg-neutral-800 transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
          >
            <RotateCw size={16} aria-hidden="true" />
          </button>
          <button
            type="button"
            aria-label="Close folder"
            title="Close folder"
            onClick={() => void closeFolder()}
            className="text-xs text-neutral-400 hover:text-neutral-200 p-1 rounded hover:bg-neutral-800 transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
          >
            <FolderX size={16} aria-hidden="true" />
          </button>
        </div>
      </div>

      {/* No Git Banner */}
      {!info.isGit && (
        <div className="bg-amber-950/60 border-b border-amber-800/60 px-4 py-1.5 text-xs text-amber-200 flex items-center justify-between">
          <span>
            This folder isn't a git repository. AI edits can't be undone easily.
          </span>
        </div>
      )}

      {error && (
        <div className="bg-red-950/60 border-b border-red-800/60 px-4 py-1.5 text-xs text-red-200 flex items-center justify-between">
          <span>{error}</span>
          <button
            type="button"
            onClick={clearError}
            className="text-xs text-red-400 hover:text-red-200 ml-2"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Main 3 Columns: the side panels shrink to their minimum, then the row scrolls sideways */}
      <div ref={columnsRef} className="flex-1 flex min-h-0 overflow-x-auto overflow-y-hidden">
        {/* Left: Tree (hidden, not unmounted, so it keeps its state) */}
        <div
          data-testid="files-panel"
          hidden={!filesOpen}
          className="app-surface bg-neutral-900/30 overflow-hidden flex flex-col"
          style={{ flex: `0 1 ${filesWidth}px`, minWidth: FILES_MIN }}
        >
          <NewEntry
            open={newAt}
            onToggle={(kind) => setNewAt(newAt?.kind === kind ? null : { kind, folder: here })}
            onClose={() => setNewAt(null)}
            onCreate={async (kind, path) => {
              const problem = await create(kind, path);
              if (!problem) {
                const tidy = path.split("/").filter((p) => p && p !== ".").join("/");
                setHere(kind === "folder" ? tidy : parentOf(tidy));
              }
              return problem;
            }}
          />
          <div className="flex-1 min-h-0">
            <FileTree
              childrenMap={children}
              expanded={expanded}
              onToggleDir={(path) => {
                setHere(path);
                void toggleDir(path);
              }}
              onOpenFile={(path) => {
                setHere(parentOf(path));
                void openFile(path);
              }}
              renaming={renaming}
              onRename={(path, name) => {
                setRenaming(null);
                void moveTo(path, parentOf(path), name);
              }}
              onRenameCancel={() => setRenaming(null)}
              onMenu={(entry, x, y) => setMenu({ entry, x, y })}
              onStartRename={startRename}
              onDelete={startDelete}
              onMove={(from, folder) => void moveTo(from, folder, from.split("/").pop() ?? from)}
            />
          </div>
        </div>
        {filesOpen && (
          <Splitter
            label="Resize file tree"
            width={filesWidth}
            min={FILES_MIN}
            max={widest(aiOpen ? aiWidth : 0)}
            grow={1}
            onChange={setFilesWidth}
            onReset={() => setFilesWidth(FILES_WIDTH)}
          />
        )}

        {/* Center: Editor or DiffView + Terminal */}
        <div
          className="flex-1 overflow-hidden bg-neutral-950 flex flex-col min-h-0"
          style={{ minWidth: EDITOR_MIN }}
        >
          <div className="flex-1 overflow-hidden flex flex-col min-h-0">
            {proposal || reviewDiff ? <DiffView /> : <EditorPane />}
          </div>
          {mountedFor !== null && (
            <div hidden={!terminalOpen} className="shrink-0">
              <Suspense fallback={<div className="h-60 bg-neutral-950" />}>
                <LazyTerminalPanel
                  key={info.path}
                  height={terminalHeight}
                  onHeightChange={setTerminalHeight}
                  onClose={() => setTerminalOpen(false)}
                />
              </Suspense>
            </div>
          )}
        </div>

        {/* Right: AI Panel */}
        {aiOpen && (
          <Splitter
            label="Resize AI panel"
            width={aiWidth}
            min={AI_MIN}
            max={widest(filesOpen ? filesWidth : 0)}
            grow={-1}
            onChange={setAiWidth}
            onReset={() => setAiWidth(AI_WIDTH)}
          />
        )}
        <div
          data-testid="ai-panel"
          hidden={!aiOpen}
          className="overflow-hidden flex flex-col"
          style={{ flex: `0 1 ${aiWidth}px`, minWidth: AI_MIN }}
        >
          <AiPanel />
        </div>
      </div>

      {/* On the page itself: a theme's blur on a panel would move fixed elements. */}
      {menu &&
        createPortal(
          <TreeMenu
            x={menu.x}
            y={menu.y}
            label={menu.entry ? `Actions for ${menu.entry.name}` : `Actions for ${info.name}`}
            items={menuItems(menu.entry)}
            onClose={() => setMenu(null)}
          />,
          document.body,
        )}
      {deleting &&
        createPortal(
          <ConfirmDialog
            title={deleting.isDir ? `Delete the folder ${deleting.name}?` : `Delete ${deleting.name}?`}
            message={
              deleting.isDir
                ? `It and everything in it go to the ${BIN}, where you can restore them.`
                : `It goes to the ${BIN}, where you can restore it.`
            }
            confirmLabel={`Move to ${BIN}`}
            onCancel={() => setDeleting(null)}
            onConfirm={() => {
              const path = deleting.path;
              setDeleting(null);
              void remove(path).then(report);
            }}
          />,
          document.body,
        )}
    </div>
  );
}
