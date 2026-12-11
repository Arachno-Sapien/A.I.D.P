// @vitest-environment jsdom

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    listAllowedCommands: vi.fn(),
    removeAllowedCommand: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    allowCommand: vi.fn().mockResolvedValue({ status: "ok", data: null }),
  },
}));

import { commands } from "../../lib/bindings";
import { AllowedCommands } from "./AllowedCommands";

describe("AllowedCommands", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(commands.listAllowedCommands).mockResolvedValue({
      status: "ok",
      data: [
        { folder: "C:/work/app", command: "npm test" },
        { folder: "C:/work/app", command: "npm run lint" },
        { folder: "C:/work/site", command: "npm test" },
      ],
    });
  });
  afterEach(() => cleanup());

  it("lists commands by folder and removes one", async () => {
    render(<AllowedCommands />);
    await waitFor(() => expect(screen.getByText("C:/work/site")).toBeTruthy());
    expect(screen.getByText("C:/work/app")).toBeTruthy();
    expect(screen.getAllByText("npm test")).toHaveLength(2);

    fireEvent.click(screen.getByRole("button", { name: "Remove npm run lint in C:/work/app" }));
    await waitFor(() => expect(screen.queryByText("npm run lint")).toBeNull());
    expect(commands.removeAllowedCommand).toHaveBeenCalledWith("C:/work/app", "npm run lint");
  });

  it("moves a command to any folder after asking", async () => {
    render(<AllowedCommands />);
    const row = await screen.findByRole("button", { name: "Allow npm run lint in any folder" });
    fireEvent.click(row);
    expect(commands.allowCommand).not.toHaveBeenCalled();

    vi.mocked(commands.listAllowedCommands).mockResolvedValue({
      status: "ok",
      data: [{ folder: "*", command: "npm run lint" }],
    });
    fireEvent.click(screen.getByRole("button", { name: "Allow in any folder" }));
    await screen.findByText("Any folder", { selector: "div" });
    expect(commands.allowCommand).toHaveBeenCalledWith("npm run lint", true);
    expect(commands.removeAllowedCommand).toHaveBeenCalledWith("C:/work/app", "npm run lint");
    // Already everywhere: only Remove is left.
    expect(screen.queryByRole("button", { name: /^Allow/ })).toBeNull();
    expect(screen.getByRole("button", { name: "Remove npm run lint in any folder" })).toBeTruthy();
  });

  it("keeps a command in its folder when it can't be allowed anywhere", async () => {
    vi.mocked(commands.allowCommand).mockResolvedValueOnce({
      status: "error",
      error: { kind: "invalidInput", message: "only in one folder" },
    });
    render(<AllowedCommands />);
    fireEvent.click(await screen.findByRole("button", { name: "Allow npm run lint in any folder" }));
    fireEvent.click(screen.getByRole("button", { name: "Allow in any folder" }));
    expect((await screen.findByRole("alert")).textContent).toContain("only in one folder");
    expect(commands.removeAllowedCommand).not.toHaveBeenCalled();
    expect(screen.getByText("npm run lint")).toBeTruthy();
  });

  it("a later successful Remove clears an earlier error", async () => {
    vi.mocked(commands.removeAllowedCommand).mockResolvedValueOnce({
      status: "error",
      error: { kind: "storage", message: "locked" },
    });
    render(<AllowedCommands />);
    await waitFor(() => expect(screen.getByText("C:/work/site")).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Remove npm run lint in C:/work/app" }));
    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Remove npm run lint in C:/work/app" }));
    await waitFor(() => expect(screen.queryByText("npm run lint")).toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says when there are none", async () => {
    vi.mocked(commands.listAllowedCommands).mockResolvedValue({ status: "ok", data: [] });
    render(<AllowedCommands />);
    await waitFor(() => expect(screen.getByText(/No commands are always allowed/)).toBeTruthy());
  });
});
