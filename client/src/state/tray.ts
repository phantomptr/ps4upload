/**
 * Keep running in the background: minimize or close to the system tray (the menu bar on macOS).
 * Desktop app only, off until turned on. Kept on this computer. The shell does the hiding
 * (src-tauri/src/tray.rs); this holds the two switches and tells it.
 */
import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { isDesktopApp } from "../lib/desktop";
import { isPhoneApp } from "../lib/pickedFiles";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const KEY = "ps4upload.tray.v1";

export interface TrayPrefs {
  minimize: boolean;
  close: boolean;
}

export interface TrayLabels {
  show: string;
  quit: string;
  tooltip: string;
}

interface TrayState extends TrayPrefs {
  /** This computer can show a tray icon (Linux needs the AppIndicator library). null: not asked yet. */
  available: boolean | null;
  error: string | null;
  set: (prefs: Partial<TrayPrefs>, labels: TrayLabels) => Promise<void>;
  /** Tells the shell the saved switches (at start, and when the language changes the menu). */
  apply: (labels: TrayLabels) => Promise<void>;
}

/** The desktop app only: a browser and the phone apps have no tray. */
export function trayPossible(): boolean {
  return isDesktopApp() && !isPhoneApp();
}

export function parseTrayPrefs(raw: string | null): TrayPrefs {
  try {
    const v = JSON.parse(raw ?? "{}") as Partial<TrayPrefs> | null;
    return { minimize: v?.minimize === true, close: v?.close === true };
  } catch {
    return { minimize: false, close: false };
  }
}

export const useTrayStore = create<TrayState>((set, get) => {
  async function tell(labels: TrayLabels) {
    if (!trayPossible()) return;
    const { minimize, close } = get();
    try {
      const r = await invoke<{ available: boolean; active: boolean }>("tray_configure", { minimize, close, labels });
      set({ available: r.available, error: null });
    } catch (e) {
      set({ error: e instanceof Error ? e.message : String(e) });
    }
  }
  return {
    ...parseTrayPrefs(safeGetItem(KEY)),
    available: null,
    error: null,
    async set(prefs, labels) {
      const next = { minimize: get().minimize, close: get().close, ...prefs };
      safeSetItem(KEY, JSON.stringify(next));
      set(next);
      await tell(labels);
    },
    apply: tell,
  };
});
