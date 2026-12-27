import { create } from "zustand";
import { commands, type KeepAlive, type TextSize, type Theme } from "../../lib/bindings";
import { appErrorText } from "../chat/appErrorText";
import { applyTextSize } from "./size";
import { applyTheme, setSystemChangeCallback } from "./theme";

export interface SettingsStore {
  theme: Theme;
  resolved: "dark" | "light";
  keepAlive: KeepAlive;
  checkUpdatesAtStart: boolean;
  customInstructions: string;
  textSize: TextSize;
  /** Percent. Rust zooms the window when it saves it. */
  zoom: number;
  loaded: boolean;
  loadError: string | null;

  load(): Promise<void>;
  setTheme(theme: Theme): Promise<void>;
  setKeepAlive(keepAlive: KeepAlive): Promise<void>;
  setTextSize(textSize: TextSize): Promise<void>;
  setZoom(zoom: number): Promise<void>;
  setCheckUpdates(enabled: boolean): Promise<void>;
  /** Saves the user's instructions: null once saved, or why it couldn't. */
  setCustomInstructions(text: string): Promise<string | null>;
}

export const useSettingsStore = create<SettingsStore>((set, get) => {
  setSystemChangeCallback((resolved) => {
    set({ resolved });
  });

  return {
    theme: "dark",
    resolved: "dark",
    keepAlive: "ollamaDefault",
    checkUpdatesAtStart: true,
    customInstructions: "",
    textSize: "medium",
    zoom: 100,
    loaded: false,
    loadError: null,

    load: async () => {
      const res = await commands.getSettings();
      if (res.status === "ok") {
        const resolved = applyTheme(res.data.theme);
        applyTextSize(res.data.textSize);
        set({
          theme: res.data.theme,
          resolved,
          keepAlive: res.data.keepAlive,
          checkUpdatesAtStart: res.data.checkUpdatesAtStart,
          customInstructions: res.data.customInstructions,
          textSize: res.data.textSize,
          zoom: res.data.zoom,
          loaded: true,
          loadError: null,
        });
      } else {
        const resolved = applyTheme("dark");
        set({
          resolved,
          loaded: true,
          loadError: appErrorText(res.error),
        });
      }
    },

    // Each setter shows the new value at once; a failed save puts the old one back and says why.
    setTheme: async (theme: Theme) => {
      const prev = get().theme;
      set({ theme, resolved: applyTheme(theme) });
      const res = await commands.setTheme(theme);
      if (res.status === "error") {
        set({ theme: prev, resolved: applyTheme(prev), loadError: appErrorText(res.error) });
      } else {
        set({ loadError: null });
      }
    },

    setKeepAlive: async (keepAlive: KeepAlive) => {
      const prev = get().keepAlive;
      set({ keepAlive });
      const res = await commands.setKeepAlive(keepAlive);
      set(
        res.status === "error"
          ? { keepAlive: prev, loadError: appErrorText(res.error) }
          : { loadError: null },
      );
    },

    setTextSize: async (textSize: TextSize) => {
      const prev = get().textSize;
      set({ textSize });
      applyTextSize(textSize);
      const res = await commands.setTextSize(textSize);
      if (res.status === "error") {
        applyTextSize(prev);
        set({ textSize: prev, loadError: appErrorText(res.error) });
      } else {
        set({ loadError: null });
      }
    },

    setZoom: async (zoom: number) => {
      const prev = get().zoom;
      set({ zoom });
      const res = await commands.setZoom(zoom);
      if (res.status === "error") {
        // A later step may have changed it since; that one stays.
        set({ zoom: get().zoom === zoom ? prev : get().zoom, loadError: appErrorText(res.error) });
      } else {
        set({ loadError: null });
      }
    },

    setCheckUpdates: async (enabled: boolean) => {
      const prev = get().checkUpdatesAtStart;
      set({ checkUpdatesAtStart: enabled });
      const res = await commands.setCheckUpdates(enabled);
      set(
        res.status === "error"
          ? { checkUpdatesAtStart: prev, loadError: appErrorText(res.error) }
          : { loadError: null },
      );
    },

    setCustomInstructions: async (text: string) => {
      const res = await commands.setCustomInstructions(text);
      if (res.status === "error") return appErrorText(res.error);
      set({ customInstructions: text.trim() });
      return null;
    },
  };
});
