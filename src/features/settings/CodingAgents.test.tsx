// @vitest-environment jsdom

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    listCustomHarnesses: vi.fn(),
    addCustomHarness: vi.fn(),
    removeCustomHarness: vi.fn(),
  },
}));

import { commands } from "../../lib/bindings";
import { CodingAgents } from "./CodingAgents";

const aider = { name: "Aider", command: "aider --model ollama_chat/{model}" };
const list = (data: (typeof aider)[]) =>
  vi.mocked(commands.listCustomHarnesses).mockResolvedValue({ status: "ok", data });
const fill = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe("CodingAgents", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    list([]);
    vi.mocked(commands.addCustomHarness).mockResolvedValue({ status: "ok", data: null });
    vi.mocked(commands.removeCustomHarness).mockResolvedValue({ status: "ok", data: null });
  });
  afterEach(() => cleanup());

  it("says what a saved command can do, and that none is saved", async () => {
    render(<CodingAgents />);
    expect(await screen.findByText("No coding agents of your own yet.")).toBeDefined();
    const text = document.body.textContent ?? "";
    expect(text).toContain("with your access");
    expect(text).toContain("{model} stands for the model's name");
    expect(text).toContain("Ollama");
    expect(text).toContain("saved as plain text");
    expect(screen.getByLabelText("Command").getAttribute("placeholder")).toBe(aider.command);
  });

  it("adds one and lists it, clearing the form", async () => {
    render(<CodingAgents />);
    await screen.findByText("No coding agents of your own yet.");
    fill("Name", aider.name);
    fill("Command", aider.command);
    list([aider]);
    fireEvent.click(screen.getByRole("button", { name: "Add" }));

    expect(await screen.findByText(aider.command)).toBeDefined();
    expect(commands.addCustomHarness).toHaveBeenCalledWith(aider.name, aider.command);
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("");
    expect((screen.getByLabelText("Command") as HTMLInputElement).value).toBe("");
  });

  it("shows why one was refused and keeps what was typed", async () => {
    vi.mocked(commands.addCustomHarness).mockResolvedValue({
      status: "error",
      error: { kind: "invalidInput", message: "That name is already taken." },
    });
    render(<CodingAgents />);
    fill("Name", "Codex");
    fill("Command", "x {model}");
    fireEvent.click(screen.getByRole("button", { name: "Add" }));

    expect((await screen.findByRole("alert")).textContent).toBe("That name is already taken.");
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Codex");
  });

  it("removes one after asking", async () => {
    list([aider]);
    render(<CodingAgents />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove Aider" }));
    expect(commands.removeCustomHarness).not.toHaveBeenCalled();
    list([]);
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));

    await waitFor(() => expect(commands.removeCustomHarness).toHaveBeenCalledWith("Aider"));
    expect(await screen.findByText("No coding agents of your own yet.")).toBeDefined();
  });
});
