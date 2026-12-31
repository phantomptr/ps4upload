/**
 * The app's own settings (the language is in state/lang.ts), kept in localStorage.
 */
import { create } from "zustand";
import { cleanHidden, cleanPinned, FIXED_NAV, storedHidden } from "../layout/navItems";
import { KEEP_PS4_AWAKE, type KeepPs4Awake } from "../lib/keepPs4Awake";
import { normalize } from "../lib/ps4Path";
import { registerSettingReload } from "../lib/liveSettings";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const STORAGE_KEY = "ps4upload.settings.v1";

/** The settings key in localStorage (the settings backup reads and writes it). */
export const SETTINGS_STORAGE_KEY = STORAGE_KEY;

/** "system" follows the computer's or phone's light or dark setting. */
export type ThemeChoice = "system" | "dark" | "light" | "peach" | "oled";
export const THEME_CHOICES: readonly ThemeChoice[] = ["system", "dark", "light", "peach", "oled"];
/** A theme as shown: "system" resolved to dark or light. */
export type ShownTheme = Exclude<ThemeChoice, "system">;

export interface Settings {
  /** A message in the app when a job finishes or fails. */
  toasts: boolean;
  /** A system notification when a job finishes or fails while the app is in the background. */
  systemNotify: boolean;
  theme: ThemeChoice;
  /** The PS4 folder Files opens in (and so where uploads go first); "" for the last one open. */
  startFolder: string;
  /** The size of everything in the app: 1 is as designed (see UI_SCALE_STEPS). */
  uiScale: number;
  /** Sidebar screens to leave out (their routes, like "/cheats"). Never Home or Settings. Stored
   *  as storedHidden writes them. */
  hiddenNav: string[];
  /** Sidebar screens shown first, in pin order. */
  pinnedNav: string[];
  /** Put the PS4 in rest mode once its uploads and installs have all finished. */
  restAfterJobs: boolean;
  /** Keep this device awake the whole time the app is open (jobs do it by themselves). */
  keepAwake: boolean;
  /** Keep the PS4 out of rest mode: during jobs, always while connected, or never. */
  keepPs4Awake: KeepPs4Awake;
  /** For a few days after an update, Home says so and links to What's new. */
  whatsNewNotice: boolean;
}

export const DEFAULT_SETTINGS: Settings = {
  toasts: true,
  systemNotify: true,
  theme: "dark",
  startFolder: "",
  uiScale: 1,
  hiddenNav: [],
  pinnedNav: [],
  restAfterJobs: false,
  keepAwake: false,
  // Off until it has run on a PS4 (payload/src/power_tick.h).
  keepPs4Awake: "off",
  whatsNewNotice: true,
};

/** The app's sizes, smallest to largest: below 0.8 rows get hard to hit, above 1.4 the phone
 *  layout overflows. */
export const UI_SCALE_STEPS: readonly number[] = [0.8, 0.9, 1, 1.1, 1.25, 1.4];

/** A stored scale as used: the nearest step, 1 for anything not a number. */
export function cleanUiScale(v: unknown): number {
  if (typeof v !== "number" || !Number.isFinite(v)) return 1;
  return UI_SCALE_STEPS.reduce((best, s) => (Math.abs(s - v) < Math.abs(best - v) ? s : best), 1);
}

export { FIXED_NAV };

/** A stored list of screens as kept: routes starting with "/", no repeats, no fixed screens (the
 *  ones that always have their place, and Settings, where a hidden screen is brought back). */
export function cleanNavList(v: unknown): string[] {
  if (!Array.isArray(v)) return [];
  const out: string[] = [];
  for (const x of v) {
    if (typeof x === "string" && x.startsWith("/") && !FIXED_NAV.includes(x) && !out.includes(x)) out.push(x);
  }
  return out;
}

/** A typed start folder as kept: an absolute PS4 path, or "" for none. */
export function cleanStartFolder(value: string): string {
  const t = value.trim();
  if (!t.startsWith("/")) return "";
  const n = normalize(t);
  return n === "/" ? "" : n;
}

const bool = (v: unknown, fallback: boolean) => (typeof v === "boolean" ? v : fallback);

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
    toasts: bool(o.toasts, DEFAULT_SETTINGS.toasts),
    systemNotify: bool(o.systemNotify, DEFAULT_SETTINGS.systemNotify),
    theme: (THEME_CHOICES as readonly unknown[]).includes(o.theme) ? (o.theme as ThemeChoice) : DEFAULT_SETTINGS.theme,
    startFolder: typeof o.startFolder === "string" ? cleanStartFolder(o.startFolder) : DEFAULT_SETTINGS.startFolder,
    uiScale: cleanUiScale(o.uiScale),
    // A screen folded into another one carries its pin or its hiding over (layout/navItems).
    hiddenNav: cleanHidden(cleanNavList(o.hiddenNav)),
    pinnedNav: cleanPinned(cleanNavList(o.pinnedNav)),
    restAfterJobs: bool(o.restAfterJobs, DEFAULT_SETTINGS.restAfterJobs),
    keepAwake: bool(o.keepAwake, DEFAULT_SETTINGS.keepAwake),
    keepPs4Awake: (KEEP_PS4_AWAKE as readonly unknown[]).includes(o.keepPs4Awake)
      ? (o.keepPs4Awake as KeepPs4Awake)
      : DEFAULT_SETTINGS.keepPs4Awake,
    whatsNewNotice: bool(o.whatsNewNotice, DEFAULT_SETTINGS.whatsNewNotice),
  };
}

/** The theme to show: "system" asks the device. */
export function resolveTheme(choice: ThemeChoice, systemLight: boolean): ShownTheme {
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
    safeSetItem(STORAGE_KEY, JSON.stringify({ ...values, hiddenNav: storedHidden(values.hiddenNav) }));
    if (patch.theme) applyTheme();
    if (patch.uiScale !== undefined) applyUiScale();
  },
}));

// A shared one (lib/sharedPrefs) changed in another browser or on another device.
registerSettingReload([STORAGE_KEY], () => {
  useSettings.setState(parseSettings(safeGetItem(STORAGE_KEY)));
  applyTheme();
  applyUiScale();
});

// ------------------------------------------------------------------ theme and size

/** The window colour of each theme (`--atmosphere-base` in index.css), for a phone's bars. */
export const WINDOW_COLOR = { dark: "#1e1e20", light: "#f5f5f7", peach: "#fbf4ee", oled: "#000000" } as const;

function systemQuery(): MediaQueryList | null {
  try {
    return typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(prefers-color-scheme: light)")
      : null;
  } catch {
    return null;
  }
}

/** Sets the theme on <html> (index.css keys each theme's colours off `data-theme`; dark has none). */
export function applyTheme(): void {
  if (typeof document === "undefined") return;
  const theme = resolveTheme(useSettings.getState().theme, systemQuery()?.matches ?? false);
  const root = document.documentElement;
  if (theme === "dark") delete root.dataset.theme;
  else root.dataset.theme = theme;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", WINDOW_COLOR[theme]);
  // The Android app paints its window this colour on the next start, before the page draws.
  try {
    (globalThis as { PS4UploadTheme?: { setBackground(c: string): void } }).PS4UploadTheme?.setBackground(
      WINDOW_COLOR[theme],
    );
  } catch {
    // A bridge that throws is treated like one that is absent.
  }
}

/** Every size in the app is in rem or follows #root's text size, and index.css multiplies both
 *  by `--ui-scale`: one number scales the whole window. */
export function applyUiScale(): void {
  if (typeof document === "undefined") return;
  const scale = useSettings.getState().uiScale;
  if (scale === 1) document.documentElement.style.removeProperty("--ui-scale");
  else document.documentElement.style.setProperty("--ui-scale", String(scale));
}

// Before the first paint, and again when the device switches between light and dark.
applyTheme();
applyUiScale();
systemQuery()?.addEventListener?.("change", applyTheme);

/** Whether a shown theme is one of the dark ones (the top bar's switch shows a sun on those). */
export function isDarkTheme(theme: ShownTheme): boolean {
  return theme === "dark" || theme === "oled";
}

/** The theme on show now ("system" resolved). */
export function shownTheme(): ShownTheme {
  return resolveTheme(useSettings.getState().theme, systemQuery()?.matches ?? false);
}
