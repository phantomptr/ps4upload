/**
 * The app's own settings (the language is in state/lang.ts), kept in localStorage.
 */
import { create } from "zustand";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const STORAGE_KEY = "ps4upload.settings.v1";

export interface Settings {
  /** A message in the app when a job finishes or fails. */
  toasts: boolean;
}

export const DEFAULT_SETTINGS: Settings = {
  toasts: true,
};

/** Stored settings as read back; anything missing or wrong is the default. */
export function parseSettings(raw: string | null): Settings {
  if (!raw) return { ...DEFAULT_SETTINGS };
  let o: Record<string, unknown>;
  try {
    const v: unknown = JSON.parse(raw);
    if (!v || typeof v !== "object") return { ...DEFAULT_SETTINGS };
    o = v as Record<string, unknown>;
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
  return {
    toasts: typeof o.toasts === "boolean" ? o.toasts : DEFAULT_SETTINGS.toasts,
  };
}

interface SettingsState extends Settings {
  set: (patch: Partial<Settings>) => void;
}

export const useSettings = create<SettingsState>((set, get) => ({
  ...parseSettings(safeGetItem(STORAGE_KEY)),
  set: (patch) => {
    set(patch);
    const { set: _set, ...values } = get();
    safeSetItem(STORAGE_KEY, JSON.stringify(values));
  },
}));
