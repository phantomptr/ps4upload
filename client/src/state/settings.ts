/**
 * The app's own settings (the language is in state/lang.ts), kept in localStorage.
 */
import { create } from "zustand";
import { normalize } from "../lib/ps4Path";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const STORAGE_KEY = "ps4upload.settings.v1";

/** "system" follows the computer's or phone's light or dark setting. */
export type ThemeChoice = "system" | "dark" | "light";
export const THEME_CHOICES: readonly ThemeChoice[] = ["system", "dark", "light"];

export interface Settings {
  /** A message in the app when a job finishes or fails. */
  toasts: boolean;
  theme: ThemeChoice;
  /** The PS4 folder Files opens in (and so where uploads go first); "" for the last one open. */
  startFolder: string;
}

export const DEFAULT_SETTINGS: Settings = {
  toasts: true,
  theme: "dark",
  startFolder: "",
};

/** A typed start folder as kept: an absolute PS4 path, or "" for none. */
export function cleanStartFolder(value: string): string {
  const t = value.trim();
  if (!t.startsWith("/")) return "";
  const n = normalize(t);
  return n === "/" ? "" : n;
}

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
    theme: (THEME_CHOICES as readonly unknown[]).includes(o.theme) ? (o.theme as ThemeChoice) : DEFAULT_SETTINGS.theme,
    startFolder: typeof o.startFolder === "string" ? cleanStartFolder(o.startFolder) : DEFAULT_SETTINGS.startFolder,
  };
}

/** The theme to show: "system" asks the device. */
export function resolveTheme(choice: ThemeChoice, systemLight: boolean): "dark" | "light" {
  return choice === "system" ? (systemLight ? "light" : "dark") : choice;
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
    if (patch.theme) applyTheme();
  },
}));

// ------------------------------------------------------------------ theme

/** The window colour of each theme (`--atmosphere-base` in index.css), for a phone's bars. */
const WINDOW_COLOR = { dark: "#1e1e20", light: "#f5f5f7" } as const;

function systemQuery(): MediaQueryList | null {
  try {
    return typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(prefers-color-scheme: light)")
      : null;
  } catch {
    return null;
  }
}

/** Sets the theme on <html> (index.css keys the light colours off `data-theme="light"`). */
export function applyTheme(): void {
  if (typeof document === "undefined") return;
  const theme = resolveTheme(useSettings.getState().theme, systemQuery()?.matches ?? false);
  const root = document.documentElement;
  if (theme === "light") root.dataset.theme = "light";
  else delete root.dataset.theme;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", WINDOW_COLOR[theme]);
}

// Before the first paint, and again when the device switches between light and dark.
applyTheme();
systemQuery()?.addEventListener?.("change", applyTheme);
