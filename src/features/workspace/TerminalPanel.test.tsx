// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { StrictMode } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";

let mockTermOnInput: ((data: string) => void) | null = null;
let mockTermOnResize: ((cols: number, rows: number) => void) | null = null;
const mockTermWrite = vi.fn();
const mockTermFit = vi.fn();
const mockTermDispose = vi.fn();
const mockTermFocus = vi.fn();
const mockTermSetFontSize = vi.fn();

vi.mock("./term", () => ({
  mountTerminal: vi.fn().mockImplementation((_el, opts) => {
    mockTermOnInput = opts.onInput;
    mockTermOnResize = opts.onResize;
    return {
      write: mockTermWrite,
      fit: mockTermFit,
      dispose: mockTermDispose,
      focus: mockTermFocus,
      setTheme: vi.fn(),
      setFontSize: mockTermSetFontSize,
      cols: 80,
      rows: 24,
    };
  }),
}));

let lastChannel: any = null;
const channels: any[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage = (_: unknown) => {};
    constructor() {
      lastChannel = this;
      channels.push(this);
    }
  },
}));

vi.mock("../../lib/bindings", () => ({
  commands: {
    terminalOpen: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    terminalWrite: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    terminalResize: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    terminalClose: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    harnessOpen: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    harnessContinue: vi.fn().mockResolvedValue(undefined),
    serverList: vi.fn().mockResolvedValue([]),
    serverAttach: vi.fn().mockResolvedValue(true),
    serverStop: vi.fn().mockResolvedValue(true),
  },
}));

import { commands } from "../../lib/bindings";
import { TerminalPanel } from "./TerminalPanel";
import { mountTerminal } from "./term";
import { useSettingsStore } from "../settings/store";
import { useWorkspaceStore } from "./store";

afterEach(() => {
  cleanup();
  useWorkspaceStore.setState({ harnesses: [], harnessTab: null, serverTab: null });
  vi.unstubAllGlobals();
});

describe("TerminalPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    lastChannel = null;
    channels.length = 0;
    mockTermOnInput = null;
    mockTermOnResize = null;
  });

  it("opens with the fitted size", async () => {
    render(<TerminalPanel />);

    await waitFor(() =>
      expect(commands.terminalOpen).toHaveBeenCalledWith(
        0,
        80,
        24,
        expect.anything(),
      ),
    );
  });

  it("starts at the text size from Settings and follows a change", () => {
    useSettingsStore.setState({ textSize: "large" });
    render(<TerminalPanel />);
    expect(vi.mocked(mountTerminal).mock.lastCall?.[1].fontSize).toBeCloseTo(13.8);

    act(() => useSettingsStore.setState({ textSize: "small" }));
    expect(mockTermSetFontSize.mock.lastCall?.[0]).toBeCloseTo(10.8);
    useSettingsStore.setState({ textSize: "medium" });
  });

  it("streams output and input", () => {
    render(<TerminalPanel />);

    expect(lastChannel).not.toBeNull();
    act(() => {
      lastChannel.onmessage({ event: "output", data: "hi" });
    });
    expect(mockTermWrite).toHaveBeenCalledWith("hi");

    expect(mockTermOnInput).not.toBeNull();
    mockTermOnInput?.("ls\r");
    expect(commands.terminalWrite).toHaveBeenCalledWith(0, "ls\r");
  });

  it("closes on unmount", async () => {
    useWorkspaceStore.setState({
      info: { name: "test", path: "/test", isGit: true },
    });

    const { unmount } = render(<TerminalPanel />);
    unmount();

    await waitFor(() => expect(commands.terminalClose).toHaveBeenCalled());
    expect(mockTermDispose).toHaveBeenCalled();
  });

  it("offers restart after exit", async () => {
    render(<TerminalPanel />);

    expect(lastChannel).not.toBeNull();
    act(() => {
      lastChannel.onmessage({ event: "exit" });
    });

    expect(mockTermWrite).toHaveBeenCalledWith("\r\n[process exited]");
    expect(screen.getByText(/process exited/i)).toBeDefined();

    const restartBtn = screen.getByRole("button", { name: /restart/i });
    fireEvent.click(restartBtn);

    await waitFor(() => expect(commands.terminalOpen).toHaveBeenCalledTimes(2));
  });

  it("ignores a replaced shell (StrictMode opens twice in dev)", async () => {
    await act(async () => {
      render(
        <StrictMode>
          <TerminalPanel />
        </StrictMode>,
      );
    });
    expect(channels).toHaveLength(2);

    act(() => {
      channels[0].onmessage({ event: "output", data: "stale" });
      channels[0].onmessage({ event: "exit" });
    });
    expect(mockTermWrite).not.toHaveBeenCalledWith("stale");
    expect(mockTermWrite).not.toHaveBeenCalledWith("\r\n[process exited]");
    expect(screen.queryByRole("button", { name: /restart/i })).toBeNull();

    act(() => {
      channels[1].onmessage({ event: "output", data: "live" });
    });
    expect(mockTermWrite).toHaveBeenCalledWith("live");
  });

  it("opens and closes one after another", async () => {
    const log: string[] = [];
    let finishFirst = () => {};
    vi.mocked(commands.terminalOpen)
      .mockImplementationOnce(() => {
        log.push("open 1");
        return new Promise((resolve) => {
          finishFirst = () => {
            log.push("open 1 done");
            resolve({ status: "ok", data: null });
          };
        });
      })
      .mockImplementationOnce(async () => {
        log.push("open 2");
        return { status: "ok", data: null };
      });
    vi.mocked(commands.terminalClose).mockImplementationOnce(async () => {
      log.push("close");
      return { status: "ok", data: null };
    });

    await act(async () => {
      render(
        <StrictMode>
          <TerminalPanel />
        </StrictMode>,
      );
    });
    expect(log).toEqual(["open 1"]);

    await act(async () => {
      finishFirst();
    });
    expect(log).toEqual(["open 1", "open 1 done", "close", "open 2"]);
  });

  it("forwards terminal resize events", () => {
    render(<TerminalPanel />);

    expect(mockTermOnResize).not.toBeNull();
    mockTermOnResize?.(120, 40);

    expect(commands.terminalResize).toHaveBeenCalledWith(0, 120, 40);
  });

  it("shows error when terminalOpen fails", async () => {
    vi.mocked(commands.terminalOpen).mockResolvedValueOnce({
      status: "error",
      error: { kind: "noFolder" },
    });

    render(<TerminalPanel />);

    expect(await screen.findByText("No folder is currently open.")).toBeDefined();
  });
});

describe("TerminalPanel server tabs", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    channels.length = 0;
    vi.mocked(commands.serverList).mockResolvedValue([
      { id: 2, command: "npm run dev", running: true },
    ]);
    useWorkspaceStore.setState({ serverTab: 2, serversVersion: 1 });
  });

  it("shows the agent's server in its own tab", async () => {
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.serverAttach).toHaveBeenCalledWith(2, expect.anything()));
    expect(screen.getByRole("tab", { name: /npm run dev/ }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("tab", { name: "Terminal" }).getAttribute("aria-selected")).toBe("false");
    // The shell keeps running behind the server tab.
    expect(commands.terminalClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("tab", { name: "Terminal" }));
    expect(useWorkspaceStore.getState().serverTab).toBeNull();
  });

  it("stopping a server closes its tab", async () => {
    render(<TerminalPanel />);
    await waitFor(() => expect(screen.getByRole("tab", { name: /npm run dev/ })).toBeTruthy());
    vi.mocked(commands.serverList).mockResolvedValue([]);
    fireEvent.click(screen.getByRole("button", { name: "Stop npm run dev" }));
    await waitFor(() => expect(commands.serverStop).toHaveBeenCalledWith(2));
    await waitFor(() => expect(screen.queryByRole("tab", { name: /npm run dev/ })).toBeNull());
    expect(useWorkspaceStore.getState().serverTab).toBeNull();
  });
});


describe("TerminalPanel harness tabs", () => {
  const label = "Claude Code · qwen3.5:2b";
  const intro = "Starting Claude Code on qwen3.5:2b…\r\n";
  const note =
    "Claude Code asks for permission itself. A.I.D.P's approval cards don't cover it.";

  beforeEach(() => {
    vi.clearAllMocks();
    channels.length = 0;
    vi.mocked(commands.serverList).mockResolvedValue([]);
    useWorkspaceStore.setState({
      harnesses: [{ id: 7, harness: "claudeCode", model: "qwen3.5:2b", connectionId: null, billedTo: null }],
      harnessTab: 7,
      serverTab: null,
    });
  });

  const tab = (name: string) => screen.getByRole("tab", { name });

  it("says what it is starting, then opens it with its id, model and size", async () => {
    render(<TerminalPanel />);

    await waitFor(() =>
      expect(commands.harnessOpen).toHaveBeenCalledWith(
        7,
        "claudeCode",
        "qwen3.5:2b",
        null,
        80,
        24,
        expect.anything(),
      ),
    );
    expect(mockTermWrite).toHaveBeenCalledWith(intro);
    expect(mockTermWrite.mock.invocationCallOrder[0]!).toBeLessThan(
      vi.mocked(commands.harnessOpen).mock.invocationCallOrder[0]!,
    );
    expect(tab(label).getAttribute("aria-selected")).toBe("true");
    expect(tab("Terminal").getAttribute("aria-selected")).toBe("false");
    expect(mockTermFocus).toHaveBeenCalled();
  });

  it("keeps saying who asks for permission, outside the terminal", async () => {
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.harnessOpen).toHaveBeenCalled());

    // The agent clears its screen; this line isn't on it.
    expect(screen.getAllByText(note)).toHaveLength(1);
    expect(screen.getByText(note).closest("[hidden]")).toBeNull();
    act(() => channels[channels.length - 1].onmessage({ event: "exit" }));
    expect(screen.getByText(note)).toBeDefined();

    fireEvent.click(tab("Terminal"));
    expect(screen.getByText(note).closest("[hidden]")).not.toBeNull();
  });

  it("is hidden, not unmounted, behind the shell", async () => {
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.harnessOpen).toHaveBeenCalled());

    fireEvent.click(tab("Terminal"));
    expect(tab("Terminal").getAttribute("aria-selected")).toBe("true");
    fireEvent.click(tab(label));
    expect(useWorkspaceStore.getState().harnessTab).toBe(7);

    expect(commands.harnessOpen).toHaveBeenCalledTimes(1);
    expect(commands.terminalClose).not.toHaveBeenCalled();
    expect(mockTermDispose).not.toHaveBeenCalled();
  });

  it("closes only that session with its ×", async () => {
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.harnessOpen).toHaveBeenCalled());

    fireEvent.click(screen.getByRole("button", { name: `Close ${label}` }));

    await waitFor(() => expect(commands.terminalClose).toHaveBeenCalledWith(7));
    expect(commands.terminalClose).toHaveBeenCalledTimes(1);
    expect(mockTermDispose).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("tab", { name: label })).toBeNull();
    expect(tab("Terminal").getAttribute("aria-selected")).toBe("true");
  });

  it("closes a session that is still starting after it has started, without holding up the shell", async () => {
    const log: string[] = [];
    let finish = () => {};
    vi.mocked(commands.harnessOpen).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          log.push("open");
          finish = () => {
            log.push("opened");
            resolve({ status: "ok", data: null });
          };
        }),
    );
    vi.mocked(commands.terminalClose).mockImplementation(async (id) => {
      log.push(`close ${id}`);
      return { status: "ok", data: null };
    });

    await act(async () => {
      render(<TerminalPanel />);
    });
    // The shell opened while the harness is still starting.
    expect(commands.terminalOpen).toHaveBeenCalled();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: `Close ${label}` }));
    });
    expect(log).toEqual(["open"]);
    await act(async () => {
      finish();
    });
    expect(log).toEqual(["open", "opened", "close 7"]);
    vi.mocked(commands.terminalClose).mockResolvedValue({ status: "ok", data: null });
  });

  it("shows why it failed, in its own tab only", async () => {
    vi.mocked(commands.harnessOpen).mockResolvedValueOnce({
      status: "error",
      error: { kind: "invalidInput", message: "m can hold only 8192 tokens." },
    });
    render(<TerminalPanel />);

    expect(await screen.findByRole("alert")).toHaveProperty(
      "textContent",
      "m can hold only 8192 tokens.",
    );
    fireEvent.click(tab("Terminal"));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("names the user's own agent by its saved name", async () => {
    useWorkspaceStore.setState({
      harnesses: [{ id: 8, harness: { custom: "Aider" }, model: "m", connectionId: null, billedTo: null }],
      harnessTab: 8,
    });
    render(<TerminalPanel />);

    await waitFor(() =>
      expect(commands.harnessOpen).toHaveBeenCalledWith(
        8,
        { custom: "Aider" },
        "m",
        null,
        80,
        24,
        expect.anything(),
      ),
    );
    expect(tab("Aider · m")).toBeDefined();
    expect(mockTermWrite).toHaveBeenCalledWith("Starting Aider on m…\r\n");
    expect(
      screen.getByText(
        "Aider has its own rules and may not ask before it acts. A.I.D.P's approval cards don't cover it.",
      ),
    ).toBeDefined();
  });

  it("is not fitted while hidden", async () => {
    const seen: (() => void)[] = [];
    const widths = new Map<Element, number>();
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(private run: () => void) {}
        observe(el: Element) {
          Object.defineProperty(el, "clientWidth", { get: () => widths.get(el) ?? 0 });
          seen.push(() => {
            widths.set(el, 500);
            this.run();
          });
          this.run();
        }
        disconnect() {}
      },
    );
    render(<TerminalPanel />);

    expect(mockTermFit).not.toHaveBeenCalled();
    act(() => seen[0]!());
    expect(mockTermFit).toHaveBeenCalledTimes(1);
  });

  it("tells a program that started late the size it is now", async () => {
    const size = { cols: 80, rows: 24 };
    const { mountTerminal } = await import("./term");
    useWorkspaceStore.setState({ harnesses: [], harnessTab: null });
    vi.mocked(mountTerminal).mockImplementationOnce(
      () =>
        ({
          write: mockTermWrite,
          fit: mockTermFit,
          focus: mockTermFocus,
          dispose: mockTermDispose,
          get cols() {
            return size.cols;
          },
          get rows() {
            return size.rows;
          },
        }) as never,
    );
    let finish = () => {};
    vi.mocked(commands.terminalOpen).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = () => resolve({ status: "ok", data: null });
        }),
    );
    await act(async () => {
      render(<TerminalPanel />);
    });
    size.cols = 120;
    await act(async () => {
      finish();
    });
    expect(commands.terminalResize).toHaveBeenCalledWith(0, 120, 24);
  });
});

describe("TerminalPanel: a cloud model's tab", () => {
  const tab = (billedTo: string | null) => ({
    harnesses: [{ id: 9, harness: "claudeCode" as const, model: "gpt", connectionId: 4, billedTo }],
    harnessTab: 9,
    serverTab: null,
  });
  const use = (paused: boolean) => ({
    event: "usage",
    data: { tokensIn: 48213, tokensCached: 31002, tokensOut: 1_934_000, paused },
  });
  // The shell's channel is first; the agent's is made after it.
  const agent = () => channels[channels.length - 1];

  beforeEach(() => {
    vi.clearAllMocks();
    channels.length = 0;
    vi.mocked(commands.serverList).mockResolvedValue([]);
    useWorkspaceStore.setState(tab("Router"));
  });

  it("opens with its connection and counts what is used, quietly", async () => {
    render(<TerminalPanel />);
    await waitFor(() =>
      expect(commands.harnessOpen).toHaveBeenCalledWith(9, "claudeCode", "gpt", 4, 80, 24, expect.anything()),
    );
    const line = () => screen.getByText(/tokens in/);
    expect(line().textContent).toBe("Billed to your Router key: 0 tokens in, 0 cached, 0 out.");

    act(() => agent().onmessage(use(false)));
    expect(line().textContent).toBe("Billed to your Router key: 48.2k tokens in, 31.0k cached, 1.9M out.");
    expect(line().title).toBe("48,213 tokens in, 31,002 cached, 1,934,000 out.");
    expect(line().closest("[aria-live], [role]:not([role=tabpanel])")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("names no bill without a key", async () => {
    useWorkspaceStore.setState(tab(null));
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.harnessOpen).toHaveBeenCalled());
    expect(screen.getByText(/tokens in/).textContent).toBe("0 tokens in, 0 cached, 0 out.");
  });

  it("says when it is paused, and Continue resumes it", async () => {
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.harnessOpen).toHaveBeenCalled());
    act(() => agent().onmessage(use(true)));

    expect(screen.getByRole("alert").textContent).toContain("Paused after 1,000,000 new tokens.");
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(commands.harnessContinue).toHaveBeenCalledWith(9);
    act(() => agent().onmessage(use(false)));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("starts counting again after a restart", async () => {
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.harnessOpen).toHaveBeenCalled());
    act(() => agent().onmessage(use(true)));
    act(() => agent().onmessage({ event: "exit" }));
    // Nothing to continue once the agent has ended.
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Restart" }));
    });
    expect(screen.getByText(/tokens in/).textContent).toContain(": 0 tokens in");
  });

  it("an Ollama model's tab has no usage line", async () => {
    useWorkspaceStore.setState({
      harnesses: [{ id: 9, harness: "claudeCode", model: "m", connectionId: null, billedTo: null }],
      harnessTab: 9,
    });
    render(<TerminalPanel />);
    await waitFor(() => expect(commands.harnessOpen).toHaveBeenCalled());
    expect(screen.queryByText(/tokens in/)).toBeNull();
  });
});
