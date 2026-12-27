// @vitest-environment jsdom

import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    getSettings: vi.fn(),
    setTextSize: vi.fn(),
    setZoom: vi.fn(),
  },
}));

import { commands } from "../../lib/bindings";
import { useSettingsStore } from "./store";

const ok = { status: "ok", data: null } as const;
const failed = {
  status: "error",
  error: { kind: "storage", message: "disk full" },
} as const;

const scale = () => document.documentElement.style.getPropertyValue("--type-scale");

describe("text size and zoom", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useSettingsStore.setState({ textSize: "medium", zoom: 100, loaded: false, loadError: null });
    document.documentElement.style.removeProperty("--type-scale");
  });

  it("loads both and applies the text size", async () => {
    vi.mocked(commands.getSettings).mockResolvedValue({
      status: "ok",
      data: {
        theme: "dark",
        keepAlive: "ollamaDefault",
        checkUpdatesAtStart: true,
        customInstructions: "",
        textSize: "large",
        zoom: 125,
      },
    });
    await useSettingsStore.getState().load();
    expect(useSettingsStore.getState()).toMatchObject({ textSize: "large", zoom: 125 });
    expect(scale()).toBe("1.15");
  });

  it("shows a new text size at once and puts the old one back if it can't be saved", async () => {
    vi.mocked(commands.setTextSize).mockResolvedValue(failed);
    const saving = useSettingsStore.getState().setTextSize("extraLarge");
    expect(scale()).toBe("1.3");
    await saving;
    expect(useSettingsStore.getState().textSize).toBe("medium");
    expect(scale()).toBe("1");
    expect(useSettingsStore.getState().loadError).toContain("disk full");
  });

  it("puts the old zoom back if it can't be saved", async () => {
    vi.mocked(commands.setZoom).mockResolvedValue(failed);
    await useSettingsStore.getState().setZoom(110);
    expect(useSettingsStore.getState().zoom).toBe(100);
    expect(useSettingsStore.getState().loadError).toContain("disk full");
  });

  it("leaves a later step alone when an earlier one fails", async () => {
    vi.mocked(commands.setZoom).mockResolvedValueOnce(failed).mockResolvedValueOnce(ok);
    const first = useSettingsStore.getState().setZoom(110);
    const second = useSettingsStore.getState().setZoom(125);
    await Promise.all([first, second]);
    expect(useSettingsStore.getState().zoom).toBe(125);
  });
});
