// Per-game controls (lib/gameControls.ts), kept per title on this device, and the title they
// are for right now (the game running on the streamed console).

import { create } from "zustand";

import { DEFAULT_CONTROLS, newControlsState, readControls, type GameControls } from "../lib/gameControls";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const KEY = "ps4upload.rp_controls.v1";

/** The controls for every game: while the PS4 does not tell which one runs. */
export const ALL_GAMES = "all";

/** The mouse aim set in 0.0.12 and older, when these controls were never saved. */
function oldMouseAim(): Record<string, GameControls> {
  const old = JSON.parse(safeGetItem("ps4upload.rp.controller.v1") ?? "null") as Record<string, unknown> | null;
  if (old?.mouseAim !== true || old.mouseTouchpad === true) return {};
  return { [ALL_GAMES]: readControls({ ...DEFAULT_CONTROLS, mouse: true, mouseSens: old.mouseSensitivity ?? 1 }) };
}

function load(): Record<string, GameControls> {
  try {
    const saved = safeGetItem(KEY);
    if (saved === null) return oldMouseAim();
    const raw = JSON.parse(saved) as Record<string, unknown>;
    const out: Record<string, GameControls> = {};
    for (const [t, v] of Object.entries(raw ?? {})) if (t === ALL_GAMES || /^[A-Z]{4}\d{5}$/.test(t)) out[t] = readControls(v);
    return out;
  } catch {
    return {};
  }
}

interface State {
  byTitle: Record<string, GameControls>;
  /** The game running on the streamed console, or null. */
  title: string | null;
  setTitle: (t: string | null) => void;
  update: (title: string, patch: Partial<GameControls>) => void;
  reset: (title: string) => void;
}

export const useGameControlsStore = create<State>((set, get) => ({
  byTitle: load(),
  title: ALL_GAMES,
  setTitle: (t) => {
    if (get().title !== t) set({ title: t });
  },
  update: (title, patch) => {
    const byTitle = { ...get().byTitle, [title]: { ...(get().byTitle[title] ?? DEFAULT_CONTROLS), ...patch } };
    safeSetItem(KEY, JSON.stringify(byTitle));
    set({ byTitle });
  },
  reset: (title) => {
    const byTitle = { ...get().byTitle };
    delete byTitle[title];
    safeSetItem(KEY, JSON.stringify(byTitle));
    set({ byTitle });
  },
}));

/** The running game's controls, or null (none set, or no game known). */
export function currentControls(): GameControls | null {
  const s = useGameControlsStore.getState();
  return s.title ? (s.byTitle[s.title] ?? s.byTitle[ALL_GAMES] ?? null) : null;
}

/** The mouse and a playing macro, between pad reads. */
export const rpControls = newControlsState();
