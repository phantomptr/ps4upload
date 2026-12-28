/**
 * Play time, per PS4 and game, for Games' "Recently played": once a minute while the app is open
 * and the PS4's helper answers, the game running on it (the app process with a title ID) gets
 * the time since the last look (at most two minutes, so a sleeping computer adds nothing).
 * Kept on this device only.
 */
import { useEffect } from "react";
import { create } from "zustand";
import { listProcesses } from "../api/engine";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useConsoleStatusStore } from "./consoleStatus";
import { useConsolesStore } from "./consoles";

const KEY = "ps4upload.playTime.v1";
const EVERY_MS = 60_000;
/** The most one look adds: longer gaps (the computer slept) count as not watched. */
const MAX_STEP_MS = 120_000;
const TITLE_ID = /^[A-Z]{4}\d{5}$/;

export interface Played {
  seconds: number;
  /** When it was last seen running (ms). */
  lastSeen: number;
}

type ByConsole = Record<string, Record<string, Played>>;

function load(): ByConsole {
  try {
    const v = JSON.parse(safeGetItem(KEY) ?? "{}") as unknown;
    return v && typeof v === "object" ? (v as ByConsole) : {};
  } catch {
    return {};
  }
}

/** The played list after one look: `titleId` ran for `stepMs` more, seen at `now`. */
export function addPlay(list: Record<string, Played>, titleId: string, stepMs: number, now: number): Record<string, Played> {
  const was = list[titleId] ?? { seconds: 0, lastSeen: 0 };
  const add = Math.max(0, Math.min(stepMs, MAX_STEP_MS)) / 1000;
  return { ...list, [titleId]: { seconds: was.seconds + Math.round(add), lastSeen: now } };
}

/** The games played last, newest first. */
export function recentlyPlayed(list: Record<string, Played> | undefined, count = 4): { titleId: string; played: Played }[] {
  return Object.entries(list ?? {})
    .map(([titleId, played]) => ({ titleId, played }))
    // Known from the engine only (state/keptPlay): nobody saw when.
    .filter((r) => r.played.lastSeen > 0)
    .sort((a, b) => b.played.lastSeen - a.played.lastSeen)
    .slice(0, count);
}

interface PlayTimeState {
  byConsole: ByConsole;
  record: (addr: string, titleId: string, stepMs: number) => void;
  reset: (addr: string) => void;
}

export const usePlayTime = create<PlayTimeState>((set, get) => ({
  byConsole: load(),
  record: (addr, titleId, stepMs) => {
    const byConsole = { ...get().byConsole, [addr]: addPlay(get().byConsole[addr] ?? {}, titleId, stepMs, Date.now()) };
    safeSetItem(KEY, JSON.stringify(byConsole));
    set({ byConsole });
  },
  reset: (addr) => {
    const byConsole = { ...get().byConsole };
    delete byConsole[addr];
    safeSetItem(KEY, JSON.stringify(byConsole));
    set({ byConsole });
  },
}));

/** Mounted once by the shell: looks at the PS4 on show once a minute while its helper answers. */
export function usePlayTimeTracking(): void {
  const addr = useConsolesStore((s) => s.selected);
  const up = useConsoleStatusStore((s) => (addr ? s.byAddr[addr]?.light === "up" : false));
  useEffect(() => {
    if (!addr || !up) return;
    let last = Date.now();
    let stopped = false;
    const look = async () => {
      if (stopped || document.visibilityState === "hidden") {
        last = Date.now();
        return;
      }
      try {
        const procs = await listProcesses(addr, { quiet: true });
        const game = procs.find((p) => p.kind === "app" && TITLE_ID.test(p.titleId));
        const now = Date.now();
        if (game && !stopped) usePlayTime.getState().record(addr, game.titleId, now - last);
        last = now;
      } catch {
        last = Date.now();
      }
    };
    const timer = setInterval(() => void look(), EVERY_MS);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [addr, up]);
}
