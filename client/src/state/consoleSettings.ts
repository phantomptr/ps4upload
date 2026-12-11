/**
 * Settings that belong to one PS4 (Settings › This PS4), by its address: rest mode after jobs,
 * keeping it awake, and bringing it up by itself.
 *
 * Before 0.0.16 the rest mode choices were one value for every PS4 (state/settings). That value
 * stays where it was, as the default: a PS4 with no choice of its own has it, so what was set
 * then goes on for each of them. Waking a PS4 for a waiting upload is the engine's (it wakes the
 * PS4 itself): GET and POST /api/transfers/settings with the PS4's address.
 *
 * Every reader asks for the PS4 it acts on, never the one on show.
 */
import { create } from "zustand";
import { getTransferSettings, setWakeForUploads } from "../api/engine";
import { KEEP_PS4_AWAKE, type KeepPs4Awake } from "../lib/keepPs4Awake";
import { registerSettingReload } from "../lib/liveSettings";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useSettings, type Settings } from "./settings";

export const CONSOLE_SETTINGS_KEY = "ps4upload.console_settings.v1";

export interface ConsoleSettings {
  /** Put it in rest mode once its uploads and installs have all finished. */
  restAfterJobs: boolean;
  /** Keep it out of rest mode: during jobs, always while connected, or never. */
  keepPs4Awake: KeepPs4Awake;
  /** Run Quick bring-up by itself when it is on and its helper is not running. */
  autoBringUp: boolean;
  /** Send the helper again by itself when it stopped while the app was connected. */
  reconnect: boolean;
  /** Send this app's helper by itself where an older one runs and nothing else does. */
  updateHelper: boolean;
  /** The playlist Quick bring-up sends before the helper; "" for none. */
  bringUpPlaylist: string;
}

type Own = Partial<ConsoleSettings>;
type Stored = Record<string, Own>;

/** How a PS4 is named in the store: its address without a port. */
export function consoleKey(addr: string): string {
  return addr.trim().toLowerCase().replace(/:\d+$/, "");
}

function own(v: unknown): Own {
  if (!v || typeof v !== "object") return {};
  const o = v as Record<string, unknown>;
  const out: Own = {};
  for (const k of ["restAfterJobs", "autoBringUp", "reconnect", "updateHelper"] as const) {
    if (typeof o[k] === "boolean") out[k] = o[k];
  }
  if ((KEEP_PS4_AWAKE as readonly unknown[]).includes(o.keepPs4Awake)) out.keepPs4Awake = o.keepPs4Awake as KeepPs4Awake;
  if (typeof o.bringUpPlaylist === "string") out.bringUpPlaylist = o.bringUpPlaylist;
  return out;
}

/** What is stored, with anything unreadable left out. */
export function parseConsoleSettings(raw: string | null): Stored {
  try {
    const v: unknown = JSON.parse(raw ?? "null");
    if (!v || typeof v !== "object" || Array.isArray(v)) return {};
    return Object.fromEntries(Object.entries(v).map(([k, s]) => [consoleKey(k), own(s)]));
  } catch {
    return {};
  }
}

/** One PS4's settings: its own over the app's. */
export function settingsOf(
  byConsole: Stored,
  addr: string | null | undefined,
  app: Pick<Settings, "restAfterJobs" | "keepPs4Awake">,
): ConsoleSettings {
  return {
    restAfterJobs: app.restAfterJobs,
    keepPs4Awake: app.keepPs4Awake,
    // Off until they have run on a PS4: each sends something to it with nobody asking.
    autoBringUp: false,
    reconnect: false,
    updateHelper: false,
    bringUpPlaylist: "",
    ...(addr ? byConsole[consoleKey(addr)] : undefined),
  };
}

interface State {
  byConsole: Stored;
  set: (addr: string, patch: Own) => void;
  /** A PS4 that answers at a new address keeps its settings. */
  move: (from: string, to: string) => void;
}

function save(byConsole: Stored) {
  safeSetItem(CONSOLE_SETTINGS_KEY, JSON.stringify(byConsole));
}

export const useConsoleSettingsStore = create<State>((set, get) => ({
  byConsole: parseConsoleSettings(safeGetItem(CONSOLE_SETTINGS_KEY)),
  set: (addr, patch) => {
    const key = consoleKey(addr);
    if (!key) return;
    const byConsole = { ...get().byConsole, [key]: { ...get().byConsole[key], ...patch } };
    save(byConsole);
    set({ byConsole });
  },
  move: (from, to) => {
    const { [consoleKey(from)]: mine, ...rest } = get().byConsole;
    if (!mine || consoleKey(from) === consoleKey(to)) return;
    const byConsole = { ...rest, [consoleKey(to)]: mine };
    save(byConsole);
    set({ byConsole });
  },
}));

// Changed in another browser or on another device (lib/sharedPrefs).
registerSettingReload([CONSOLE_SETTINGS_KEY], () =>
  useConsoleSettingsStore.setState({ byConsole: parseConsoleSettings(safeGetItem(CONSOLE_SETTINGS_KEY)) }),
);

/** One PS4's settings now. */
export function consoleSettings(addr: string | null | undefined): ConsoleSettings {
  return settingsOf(useConsoleSettingsStore.getState().byConsole, addr, useSettings.getState());
}

/** One PS4's settings, following changes. */
export function useConsoleSettings(addr: string | null | undefined): ConsoleSettings {
  const byConsole = useConsoleSettingsStore((s) => s.byConsole);
  const restAfterJobs = useSettings((s) => s.restAfterJobs);
  const keepPs4Awake = useSettings((s) => s.keepPs4Awake);
  return settingsOf(byConsole, addr, { restAfterJobs, keepPs4Awake });
}

/** Everything kept for a PS4 goes with it to its new address: what is here, and the engine's. */
export function moveConsoleSettings(from: string, to: string): void {
  useConsoleSettingsStore.getState().move(from, to);
  void getTransferSettings({ quiet: true }, from)
    .then((s) => setWakeForUploads(s.wakeForUploads, to, { quiet: true }))
    .catch(() => {
      // No engine: the new address has the app's own choice.
    });
}
