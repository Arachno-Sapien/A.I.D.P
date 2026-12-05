// @vitest-environment jsdom

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: { startLocalApp: vi.fn() },
}));

import { commands } from "../../lib/bindings";
import { StoppedApps } from "./StoppedApps";

describe("StoppedApps", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  afterEach(() => {
    cleanup();
  });

  it("shows nothing when no app is stopped", () => {
    const { container } = render(<StoppedApps apps={[]} onChanged={() => {}} />);
    expect(container.textContent).toBe("");
  });

  it("Start runs LM Studio's server, is disabled meanwhile, then checks again", async () => {
    let finish: (v: { status: "ok"; data: null }) => void = () => {};
    vi.mocked(commands.startLocalApp).mockReturnValue(new Promise((r) => (finish = r)));
    const onChanged = vi.fn();
    render(<StoppedApps apps={["lmStudio"]} onChanged={onChanged} />);

    expect(screen.getByRole("heading", { name: "LM Studio" })).toBeDefined();
    expect(screen.getByText("Stopped")).toBeDefined();
    expect(screen.getByText("LM Studio is installed but its local server isn't running.")).toBeDefined();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));

    expect(commands.startLocalApp).toHaveBeenCalledWith("lmStudio");
    const busy = screen.getByRole("button", { name: "Starting…" }) as HTMLButtonElement;
    expect(busy.disabled).toBe(true);
    finish({ status: "ok", data: null });
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
  });

  it("a failed start shows what went wrong and keeps the card", async () => {
    vi.mocked(commands.startLocalApp).mockResolvedValue({
      status: "error",
      error: { kind: "localApp", message: "Error: port 1235 is in use" },
    });
    const onChanged = vi.fn();
    render(<StoppedApps apps={["lmStudio"]} onChanged={onChanged} />);

    fireEvent.click(screen.getByRole("button", { name: "Start" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Error: port 1235 is in use");
    expect(onChanged).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Start" })).toBeDefined();
  });

  it("Open Jan opens Jan, says how to start its server, and Check again checks", async () => {
    vi.mocked(commands.startLocalApp).mockResolvedValue({ status: "ok", data: null });
    const onChanged = vi.fn();
    render(<StoppedApps apps={["jan"]} onChanged={onChanged} />);

    expect(screen.getByText("Jan is installed but its local server isn't running.")).toBeDefined();
    fireEvent.click(screen.getByRole("button", { name: "Open Jan" }));

    expect(commands.startLocalApp).toHaveBeenCalledWith("jan");
    expect(
      await screen.findByText(
        "In Jan, open Settings → Local API Server and click Start Server. Turn on Enable on startup there to have it start with Jan.",
      ),
    ).toBeDefined();
    expect(onChanged).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    expect(onChanged).toHaveBeenCalledTimes(1);
  });
});
