// @vitest-environment jsdom

import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    getSettings: vi.fn().mockResolvedValue({
      status: "ok",
      data: { theme: "dark", keepAlive: "ollamaDefault", customInstructions: "" },
    }),
    setTheme: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    setKeepAlive: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    setTextSize: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    setZoom: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    setDefaultModel: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    setCheckUpdates: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    setCustomInstructions: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    listMcpServers: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    listCustomHarnesses: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    listAllowedCommands: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    appVersion: vi.fn().mockResolvedValue("0.1.0"),
    checkUpdate: vi.fn(),
    listConnections: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    chatModels: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
  },
}));

import { commands } from "../../lib/bindings";
import { useModelsStore } from "../models/store";
import { useSettingsStore } from "./store";
import { SettingsScreen } from "./SettingsScreen";
import { useUpdatesStore } from "./updates";

describe("SettingsScreen", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useSettingsStore.setState({
      theme: "dark",
      keepAlive: "ollamaDefault",
      checkUpdatesAtStart: true,
      loaded: true,
      loadError: null,
      customInstructions: "",
      textSize: "medium",
      zoom: 100,
    });
    useUpdatesStore.setState({
      version: null,
      found: null,
      checking: false,
      upToDate: false,
      error: null,
    });
    useModelsStore.setState({
      connections: [],
      chatModels: [
        {
          connectionId: 1,
          connectionLabel: "OpenRouter",
          modelId: "m1",
          displayName: "Model 1",
          isDefault: true,
          supportsTools: null,
          isLocal: false,
          contextTokens: null,
        },
        {
          connectionId: 3,
          connectionLabel: "Ollama (local)",
          modelId: "qwen2.5-coder:1.5b",
          displayName: "qwen2.5-coder:1.5b",
          isDefault: false,
          supportsTools: true,
          isLocal: true,
          contextTokens: 8192,
        },
      ],
      selected: { connectionId: 1, modelId: "m1" },
      loaded: true,
    });
  });

  afterEach(() => {
    cleanup();
  });

  const box = () =>
    screen.getByRole("textbox", { name: "Your instructions" }) as HTMLTextAreaElement;
  const save = () => screen.queryByRole("button", { name: "Save" });
  const type = (value: string) => fireEvent.change(box(), { target: { value } });

  it("shows Save only when there is something to save, and saves it trimmed", async () => {
    useSettingsStore.setState({ customInstructions: "Be brief." });
    render(<SettingsScreen />);
    expect(box().value).toBe("Be brief.");
    expect(
      screen.getByText(/Added to every chat and task\. Coding agents opened with Open in… don't get them\./),
    ).toBeTruthy();
    expect(save()).toBeNull();
    type("Be brief.  ");
    expect(save()).toBeNull();

    type("  Be kind.  ");
    await act(async () => fireEvent.click(save()!));
    expect(commands.setCustomInstructions).toHaveBeenCalledWith("  Be kind.  ");
    expect(box().value).toBe("Be kind.");
    expect(save()).toBeNull();
  });

  it("keeps what was typed and says why when it can't be saved", async () => {
    vi.mocked(commands.setCustomInstructions).mockResolvedValue({
      status: "error",
      error: { kind: "invalidInput", message: "Your instructions have hidden characters." },
    });
    render(<SettingsScreen />);
    type("x");
    await act(async () => fireEvent.click(save()!));
    expect(screen.getByRole("alert").textContent).toBe("Your instructions have hidden characters.");
    expect(box().value).toBe("x");
    expect(save()).toBeTruthy();
  });

  it("counts the characters near the limit", () => {
    render(<SettingsScreen />);
    type("a".repeat(100));
    expect(screen.queryByText(/of 4000 characters/)).toBeNull();
    type("a".repeat(3900));
    expect(screen.getByText("3900 of 4000 characters")).toBeTruthy();
  });

  it("changes the font size", async () => {
    render(<SettingsScreen />);
    const group = screen.getByRole("group", { name: "Font size" });
    const button = (name: string) => within(group).getByRole("button", { name });
    expect(button("Default").getAttribute("aria-pressed")).toBe("true");
    // Seen on screen; the group's own name is what a screen reader says.
    expect(within(group).getByText("Font size").getAttribute("aria-hidden")).toBe("true");
    await act(async () => fireEvent.click(button("Extra large")));
    expect(commands.setTextSize).toHaveBeenCalledWith("extraLarge");
    expect(button("Extra large").getAttribute("aria-pressed")).toBe("true");
  });

  it("zooms in, out and back to 100%, and stops at the ends", async () => {
    render(<SettingsScreen />);
    const button = (name: string) =>
      screen.getByRole("button", { name }) as HTMLButtonElement;
    const shown = () => screen.getByRole("status", { name: "Zoom" }).textContent;
    expect(shown()).toBe("100%");
    await act(async () => fireEvent.click(button("Zoom in")));
    expect(commands.setZoom).toHaveBeenLastCalledWith(110);
    expect(shown()).toBe("110%");
    await act(async () => fireEvent.click(button("Zoom out")));
    expect(shown()).toBe("100%");

    // Off at an end without being disabled, which would drop the keyboard focus.
    const off = (name: string) => button(name).getAttribute("aria-disabled") === "true";
    act(() => useSettingsStore.setState({ zoom: 200 }));
    expect(off("Zoom in")).toBe(true);
    expect(button("Zoom in").disabled).toBe(false);
    vi.mocked(commands.setZoom).mockClear();
    await act(async () => fireEvent.click(button("Zoom in")));
    expect(commands.setZoom).not.toHaveBeenCalled();
    await act(async () => fireEvent.click(button("Reset")));
    expect(commands.setZoom).toHaveBeenLastCalledWith(100);
    act(() => useSettingsStore.setState({ zoom: 50 }));
    expect(off("Zoom out")).toBe(true);
    expect(off("Zoom in")).toBe(false);
    vi.mocked(commands.setZoom).mockClear();
    await act(async () => fireEvent.click(button("Zoom out")));
    expect(commands.setZoom).not.toHaveBeenCalled();
  });

  it("changes the default model", async () => {
    render(<SettingsScreen />);

    const select = screen.getByLabelText("Default model") as HTMLSelectElement;
    expect(select.value).toBe("1:m1");

    fireEvent.change(select, { target: { value: "3:qwen2.5-coder:1.5b" } });

    expect(commands.setDefaultModel).toHaveBeenCalledWith(
      3,
      "qwen2.5-coder:1.5b",
    );
  });

  it("offers every theme and marks the chosen one", () => {
    render(<SettingsScreen />);
    // One named group, so a screen reader says what the seven buttons choose.
    const group = screen.getByRole("group", { name: "Theme" });
    for (const name of ["System", "Dark", "Light", "Glass", "Soft", "Cyber", "Elegant"]) {
      expect(within(group).getByRole("button", { name })).toBeDefined();
    }
    expect(screen.getByRole("button", { name: "Dark" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Cyber" }).getAttribute("aria-pressed")).toBe("false");

    fireEvent.click(screen.getByRole("button", { name: "Cyber" }));
    expect(commands.setTheme).toHaveBeenCalledWith("cyber");
    expect(screen.getByRole("button", { name: "Cyber" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("saves theme and keep alive", async () => {
    render(<SettingsScreen />);

    // Click Light theme
    const lightBtn = screen.getByRole("button", { name: "Light" });
    fireEvent.click(lightBtn);

    expect(commands.setTheme).toHaveBeenCalledWith("light");

    // Click 1 hour keep alive
    const oneHourOpt = screen.getByRole("button", { name: /1 hour/i });
    fireEvent.click(oneHourOpt);

    expect(commands.setKeepAlive).toHaveBeenCalledWith("oneHour");
  });

  it("Check for updates reports each result", async () => {
    vi.mocked(commands.checkUpdate).mockResolvedValueOnce({ status: "ok", data: null });
    render(<SettingsScreen />);
    expect(await screen.findByText("Version 0.1.0")).toBeDefined();

    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByText("You're up to date.")).toBeDefined();

    vi.mocked(commands.checkUpdate).mockResolvedValueOnce({
      status: "error",
      error: { kind: "update", message: "Couldn't check for updates: offline" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByText("Couldn't check for updates: offline")).toBeDefined();
    expect(screen.queryByText("You're up to date.")).toBeNull();
  });

  it("shows Updates last", async () => {
    render(<SettingsScreen />);
    await screen.findByText("Version 0.1.0");
    const titles = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(titles).toEqual([
      "Default model",
      "Your instructions",
      "Theme",
      "Size",
      "Keep local models loaded",
      "Outside tools (MCP)",
      "Coding agents",
      "Commands that run without asking",
      "Updates",
    ]);
  });

  it("marks the chosen keep-loaded option for screen readers", () => {
    render(<SettingsScreen />);
    const group = screen.getByRole("group", { name: "Keep local models loaded" });
    const chosen = within(group).getByRole("button", { name: /Ollama default/ });
    expect(chosen.getAttribute("aria-pressed")).toBe("true");
    expect(
      within(group).getByRole("button", { name: "1 hour" }).getAttribute("aria-pressed"),
    ).toBe("false");
  });

  it("a failed default-model save says so", async () => {
    vi.mocked(commands.setDefaultModel).mockResolvedValueOnce({
      status: "error",
      error: { kind: "storage", message: "locked" },
    });
    render(<SettingsScreen />);
    fireEvent.change(screen.getByLabelText("Default model"), {
      target: { value: "3:qwen2.5-coder:1.5b" },
    });
    expect(
      await screen.findByText("Couldn't read or write the local database: locked"),
    ).toBeDefined();
  });

  it("a failed theme, keep-alive or update-check save reverts and says so", async () => {
    const err = { status: "error" as const, error: { kind: "storage" as const, message: "locked" } };
    const text = "Couldn't read or write the local database: locked";
    vi.mocked(commands.setTheme).mockResolvedValueOnce(err);
    vi.mocked(commands.setKeepAlive).mockResolvedValueOnce(err);
    vi.mocked(commands.setCheckUpdates).mockResolvedValueOnce(err);

    await useSettingsStore.getState().setTheme("light");
    expect(useSettingsStore.getState().theme).toBe("dark");
    expect(useSettingsStore.getState().loadError).toBe(text);

    await useSettingsStore.getState().setKeepAlive("oneHour");
    expect(useSettingsStore.getState().keepAlive).toBe("ollamaDefault");

    await useSettingsStore.getState().setCheckUpdates(false);
    expect(useSettingsStore.getState().checkUpdatesAtStart).toBe(true);

    await useSettingsStore.getState().setKeepAlive("oneHour");
    expect(useSettingsStore.getState().keepAlive).toBe("oneHour");
    expect(useSettingsStore.getState().loadError).toBeNull();
  });

  it("turns the start-up update check off", () => {
    render(<SettingsScreen />);
    const box = screen.getByRole("checkbox", { name: "Check for updates at start" });
    expect((box as HTMLInputElement).checked).toBe(true);
    fireEvent.click(box);
    expect(commands.setCheckUpdates).toHaveBeenCalledWith(false);
  });
});

