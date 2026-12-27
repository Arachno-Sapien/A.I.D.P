import { Channel } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { commands, type HarnessUse, type ServerInfo, type TerminalEvent } from "../../lib/bindings";
import { useSettingsStore } from "../settings/store";
import { TEXT_SCALE } from "../settings/size";
import { THEMES } from "../settings/themes";
import { appErrorText } from "../chat/appErrorText";
import { harnessLabel, maxTerminalHeight, useWorkspaceStore } from "./store";
import { mountTerminal, type MountedTerminal } from "./term";
import { workspaceErrorText } from "./workspaceErrorText";

// Each open replaces the terminal with its id, so one id's opens and closes must
// reach Rust in the order they were made: in dev, StrictMode opens, closes and
// opens again at once, and a folder change closes then opens. Ids don't wait for
// each other: a coding agent can take a while to start.
const queues = new Map<number, Promise<unknown>>();
function inOrder<T>(id: number, call: () => Promise<T>): Promise<T> {
  const pending = queues.get(id) ?? Promise.resolve();
  const next = pending.then(call, call);
  queues.set(id, next.catch(() => undefined));
  return next;
}

function useTerminalTheme() {
  const resolved = useSettingsStore((s) => s.resolved);
  const cursor = useSettingsStore((s) =>
    s.theme === "cyber" ? THEMES.cyber.vars["--color-accent"] : undefined,
  );
  return { resolved, cursor };
}

/** The terminal's text in pixels: 12, times the Font size setting. */
function useTerminalFontSize() {
  return useSettingsStore((s) => 12 * TEXT_SCALE[s.textSize]);
}

/** 48.2k, 1.3M: short enough for the line above a terminal. */
function shortCount(n: number): string {
  if (n < 1000) return String(n);
  return n < 999_950 ? `${(n / 1000).toFixed(1)}k` : `${(n / 1_000_000).toFixed(1)}M`;
}

/** Whose key a cloud model's agent is billed to, and what it has used (decision 0045). */
function UsageLine({ billedTo, used }: { billedTo: string | null; used: HarnessUse | null }) {
  const [input, cached, output] = [used?.tokensIn ?? 0, used?.tokensCached ?? 0, used?.tokensOut ?? 0];
  const said = (count: (n: number) => string) =>
    `${count(input)} tokens in, ${count(cached)} cached, ${count(output)} out.`;
  return (
    // No aria-live: it changes with every request.
    <p
      className="px-3 py-0.5 text-2xs text-neutral-400 truncate shrink-0"
      title={said((n) => n.toLocaleString("en-US"))}
    >
      {billedTo !== null && `Billed to your ${billedTo} key: `}
      {said(shortCount)}
    </p>
  );
}

function shortCommand(command: string): string {
  return command.length > 30 ? `${command.slice(0, 29)}…` : command;
}

/**
 * Fits the terminal when `el` changes size, but not while it is hidden: fitting
 * a view 0 wide would shrink a running program to a few columns.
 */
function fitOnResize(term: MountedTerminal, el: HTMLElement): () => void {
  if (typeof ResizeObserver === "undefined") return () => {};
  const ro = new ResizeObserver(() => {
    if (el.clientWidth > 0) term.fit();
  });
  ro.observe(el);
  return () => ro.disconnect();
}

/** A server the agent started, read-only: its kept output, then what it prints next. */
function ServerView({ id, onExit }: { id: number; onExit: () => void }) {
  const containerRef = useRef<HTMLDivElement>(null);
  const { resolved, cursor } = useTerminalTheme();
  const termRef = useRef<MountedTerminal | null>(null);
  const fontSize = useTerminalFontSize();
  // Read when the view mounts; later changes go through setTheme and setFontSize.
  const themeRef = useRef({ resolved, cursor, fontSize });

  useEffect(() => {
    termRef.current?.setTheme(resolved, cursor);
  }, [resolved, cursor]);

  useEffect(() => {
    termRef.current?.setFontSize(fontSize);
  }, [fontSize]);

  useEffect(() => {
    if (!containerRef.current) return;
    const term = mountTerminal(containerRef.current, {
      fontSize: themeRef.current.fontSize,
      theme: themeRef.current.resolved,
      cursor: themeRef.current.cursor,
      onInput: () => {},
      onResize: () => {},
    });
    termRef.current = term;
    let live = true;
    const channel = new Channel<TerminalEvent>();
    channel.onmessage = (ev: TerminalEvent) => {
      if (!live) return;
      if (ev.event === "output") {
        term.write(ev.data);
      } else if (ev.event === "exit") {
        term.write("\r\n[server exited]");
        onExit();
      }
    };
    void commands.serverAttach(id, channel);

    const unwatch = fitOnResize(term, containerRef.current);
    return () => {
      live = false;
      unwatch();
      term.dispose();
      termRef.current = null;
    };
  }, [id, onExit]);

  return <div ref={containerRef} className="h-full w-full" />;
}

interface PtyViewProps {
  /** The terminal's id in Rust: 0 is the shell. */
  id: number;
  visible: boolean;
  /** A line written before each start; the program may clear it away. */
  intro?: string;
  /** A line that stays above the terminal. */
  note?: string;
  /** Set for a cloud model: its usage shows, and it can pause. */
  cloud?: { billedTo: string | null };
  /** Starts the program: null once it runs, else why it didn't. */
  open: (cols: number, rows: number, out: Channel<TerminalEvent>) => Promise<string | null>;
}

const openShell: PtyViewProps["open"] = async (cols, rows, out) => {
  const res = await commands.terminalOpen(0, cols, rows, out);
  return res.status === "error" ? workspaceErrorText(res.error) : null;
};

/**
 * A program the user types into. It stays mounted while hidden, so it keeps
 * running; unmounting ends it.
 */
function PtyView({ id, visible, intro, note, cloud, open }: PtyViewProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<MountedTerminal | null>(null);
  // Events from a replaced program (its exit above all) must not reach the screen.
  const channelRef = useRef<Channel<TerminalEvent> | null>(null);
  const [isExited, setIsExited] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [used, setUsed] = useState<HarnessUse | null>(null);
  const { resolved, cursor } = useTerminalTheme();
  const fontSize = useTerminalFontSize();
  // Read at each start; a new render must not restart the program.
  const startRef = useRef({ intro, open });
  startRef.current = { intro, open };

  useEffect(() => {
    termRef.current?.setTheme(resolved, cursor);
  }, [resolved, cursor]);

  useEffect(() => {
    termRef.current?.setFontSize(fontSize);
  }, [fontSize]);

  const start = useCallback(async () => {
    const term = termRef.current;
    if (!term) return;
    setIsExited(false);
    setError(null);
    setUsed(null);
    const channel = new Channel<TerminalEvent>();
    channelRef.current = channel;
    channel.onmessage = (ev: TerminalEvent) => {
      if (channelRef.current !== channel) return;
      if (ev.event === "output") {
        termRef.current?.write(ev.data);
      } else if (ev.event === "exit") {
        termRef.current?.write("\r\n[process exited]");
        setIsExited(true);
      } else if (ev.event === "usage") {
        setUsed(ev.data);
      }
    };
    const { intro, open } = startRef.current;
    if (intro) term.write(`${intro}\r\n`);
    const { cols, rows } = term;
    const problem = await inOrder(id, () => open(cols, rows, channel));
    if (channelRef.current !== channel) return;
    if (problem !== null) {
      setError(problem);
    } else if (term.cols !== cols || term.rows !== rows) {
      // Resized while it was starting, when there was nothing to tell yet.
      void commands.terminalResize(id, term.cols, term.rows);
    }
  }, [id]);

  useEffect(() => {
    if (!containerRef.current) return;

    const term = mountTerminal(containerRef.current, {
      fontSize,
      theme: resolved,
      cursor,
      onInput: (data) => {
        void commands.terminalWrite(id, data);
      },
      onResize: (cols, rows) => {
        void commands.terminalResize(id, cols, rows);
      },
    });
    termRef.current = term;

    void start();
    const unwatch = fitOnResize(term, containerRef.current);

    return () => {
      unwatch();
      term.dispose();
      termRef.current = null;
      channelRef.current = null;
      void inOrder(id, () => commands.terminalClose(id));
    };
  }, [id, start]);

  // A coding agent's tab is there to be typed into.
  useEffect(() => {
    if (visible && id !== 0) termRef.current?.focus();
  }, [visible, id]);

  return (
    <div hidden={!visible} className="flex-1 min-h-0 flex flex-col overflow-hidden bg-neutral-950">
      {note && <p className="px-3 py-0.5 text-2xs text-neutral-400">{note}</p>}
      {cloud && <UsageLine billedTo={cloud.billedTo} used={used} />}
      {used?.paused && !isExited && (
        <div
          role="alert"
          className="self-start mx-2 mt-1 flex items-center gap-2 text-amber-400 bg-amber-950/40 px-2 py-0.5 rounded border border-amber-800/40 text-2xs"
        >
          <span>Paused after 1,000,000 new tokens.</span>
          <button
            type="button"
            onClick={() => void commands.harnessContinue(id)}
            className="underline hover:text-amber-200 cursor-pointer font-medium"
          >
            Continue
          </button>
        </div>
      )}
      {error && (
        <div
          role="alert"
          className="self-start mx-2 mt-1 text-red-400 bg-red-950/40 px-2 py-0.5 rounded border border-red-800/40 text-2xs"
        >
          {error}
        </div>
      )}
      {isExited && (
        <div className="self-start mx-2 mt-1 flex items-center gap-2 text-amber-400 bg-amber-950/40 px-2 py-0.5 rounded border border-amber-800/40 text-2xs">
          <span>Process exited.</span>
          <button
            type="button"
            onClick={() => void start()}
            className="underline hover:text-amber-200 cursor-pointer font-medium"
          >
            Restart
          </button>
        </div>
      )}
      <div ref={containerRef} className="flex-1 min-h-0 p-2 overflow-hidden" />
    </div>
  );
}

export interface TerminalPanelProps {
  height?: number;
  onHeightChange?: (height: number) => void;
  onClose?: () => void;
}

export function TerminalPanel({
  height,
  onHeightChange,
  onClose,
}: TerminalPanelProps) {
  const [isDragging, setIsDragging] = useState(false);
  const [servers, setServers] = useState<ServerInfo[]>([]);
  const serverTab = useWorkspaceStore((s) => s.serverTab);
  const serversVersion = useWorkspaceStore((s) => s.serversVersion);
  const harnesses = useWorkspaceStore((s) => s.harnesses);
  const harnessTab = useWorkspaceStore((s) => s.harnessTab);
  const { setServerTab, refreshServers, showHarness, closeHarness } = useWorkspaceStore.getState();

  useEffect(() => {
    let live = true;
    void commands.serverList().then((list) => {
      if (live) setServers(list);
    });
    return () => {
      live = false;
    };
  }, [serversVersion]);

  // Resizing via drag handle
  useEffect(() => {
    if (!isDragging) return;

    const handleMouseMove = (e: MouseEvent) => {
      const windowHeight = window.innerHeight;
      const newHeight = windowHeight - e.clientY;
      const minHeight = 100;
      const clamped = Math.max(minHeight, Math.min(maxTerminalHeight(), newHeight));
      onHeightChange?.(clamped);
    };

    const handleMouseUp = () => {
      setIsDragging(false);
    };

    window.addEventListener("mousemove", handleMouseMove);
    window.addEventListener("mouseup", handleMouseUp);
    return () => {
      window.removeEventListener("mousemove", handleMouseMove);
      window.removeEventListener("mouseup", handleMouseUp);
    };
  }, [isDragging, onHeightChange]);

  const showing = servers.some((s) => s.id === serverTab) ? serverTab : null;
  const agent = harnesses.some((h) => h.id === harnessTab) ? harnessTab : null;
  const shell = showing === null && agent === null;
  const stopServer = async (id: number) => {
    await commands.serverStop(id);
    if (useWorkspaceStore.getState().serverTab === id) setServerTab(null);
    refreshServers();
  };
  const tabClass = (selected: boolean) =>
    `px-2 py-0.5 rounded cursor-pointer ${selected ? "bg-neutral-800 text-neutral-100" : "text-neutral-400 hover:text-neutral-200"}`;

  return (
    <div
      style={height ? { height } : undefined}
      className={`flex flex-col bg-neutral-950 border-t border-neutral-800 text-neutral-100 select-none overflow-hidden shrink-0 ${height ? "" : "h-60"}`}
    >
      {/* Resizing handle */}
      <div
        onMouseDown={() => setIsDragging(true)}
        className="h-1 w-full hover:bg-neutral-600 active:bg-neutral-500 cursor-row-resize transition-colors"
      />

      {/* Terminal header */}
      <div className="flex items-center justify-between px-3 py-1 bg-neutral-900/60 border-b border-neutral-800/80 text-xs">
        <div className="flex items-center gap-3 min-w-0">
          <div role="tablist" aria-label="Terminals" className="flex items-center gap-1 min-w-0 overflow-x-auto">
            <button
              type="button"
              role="tab"
              aria-selected={shell}
              onClick={() => setServerTab(null)}
              className={`font-semibold ${tabClass(shell)}`}
            >
              Terminal
            </button>
            {servers.map((server) => (
              <span key={server.id} className="flex items-center shrink-0">
                <button
                  type="button"
                  role="tab"
                  aria-selected={showing === server.id}
                  title={server.command}
                  onClick={() => setServerTab(server.id)}
                  className={`flex items-center gap-1.5 font-mono ${tabClass(showing === server.id)}`}
                >
                  <span
                    aria-hidden="true"
                    className={`inline-block w-1.5 h-1.5 rounded-full ${server.running ? "bg-green-500" : "bg-neutral-500"}`}
                  />
                  {shortCommand(server.command)}
                </button>
                <button
                  type="button"
                  aria-label={`Stop ${server.command}`}
                  title={server.running ? "Stop the server" : "Close"}
                  onClick={() => void stopServer(server.id)}
                  className="px-1 text-neutral-500 hover:text-neutral-200 cursor-pointer"
                >
                  ×
                </button>
              </span>
            ))}
            {harnesses.map((h) => {
              const name = `${harnessLabel(h.harness)} · ${h.model}`;
              return (
                <span key={h.id} className="flex items-center shrink-0">
                  <button
                    type="button"
                    role="tab"
                    aria-selected={agent === h.id}
                    onClick={() => showHarness(h.id)}
                    className={tabClass(agent === h.id)}
                  >
                    {name}
                  </button>
                  <button
                    type="button"
                    aria-label={`Close ${name}`}
                    title="Close"
                    onClick={() => closeHarness(h.id)}
                    className="px-1 text-neutral-500 hover:text-neutral-200 cursor-pointer"
                  >
                    ×
                  </button>
                </span>
              );
            })}
          </div>
        </div>
        {onClose && (
          <button
            type="button"
            aria-label="Close terminal"
            onClick={onClose}
            className="text-neutral-400 hover:text-neutral-200 px-1 rounded hover:bg-neutral-800 transition-colors cursor-pointer"
          >
            ×
          </button>
        )}
      </div>

      {/* The shell and the agents stay mounted behind other tabs, so they keep running. */}
      <PtyView id={0} visible={shell} open={openShell} />
      {harnesses.map((h) => (
        <PtyView
          key={h.id}
          id={h.id}
          visible={agent === h.id}
          intro={`Starting ${harnessLabel(h.harness)} on ${h.model}…`}
          note={`${harnessLabel(h.harness)} ${
            // Some, such as Aider, edit files without asking.
            typeof h.harness === "string"
              ? "asks for permission itself"
              : "has its own rules and may not ask before it acts"
          }. A.I.D.P's approval cards don't cover it.`}
          cloud={h.connectionId === null ? undefined : { billedTo: h.billedTo }}
          open={async (cols, rows, out) => {
            const res = await commands.harnessOpen(
              h.id,
              h.harness,
              h.model,
              h.connectionId,
              cols,
              rows,
              out,
            );
            return res.status === "error" ? appErrorText(res.error) : null;
          }}
        />
      ))}
      {showing !== null && (
        <div className="flex-1 p-2 overflow-hidden bg-neutral-950">
          <ServerView id={showing} onExit={refreshServers} />
        </div>
      )}
    </div>
  );
}

export default TerminalPanel;
