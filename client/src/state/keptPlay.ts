/**
 * The whole play time per PS4 and game, as the engine keeps it (engine play_history.rs): counted for
 * every window and device that uses it, or set by hand. `usePlayed` puts it over what this device
 * saw itself (state/playTime), which still says when a game was last played.
 */
import { useEffect, useMemo } from "react";
import { create } from "zustand";
import { playHistory, setPlayTotal } from "../api/engine";
import { usePlayTime, type Played } from "./playTime";

export interface KeptTitle {
  /** What was counted. */
  secs: number;
  total: number;
  chosen: boolean;
}

export interface KeptPlay {
  titles: Readonly<Record<string, KeptTitle>>;
  canSet: boolean;
}

export const useKeptPlayStore = create<{ byConsole: Record<string, KeptPlay> }>(() => ({ byConsole: {} }));

const put = (addr: string, kept: KeptPlay) => useKeptPlayStore.setState((s) => ({ byConsole: { ...s.byConsole, [addr]: kept } }));

/** Counts the changes made here per PS4: an answer asked for before one does not undo it. */
const changes = new Map<string, number>();
const changed = (addr: string) => changes.set(addr, (changes.get(addr) ?? 0) + 1);
const loading = new Map<string, Promise<void>>();

/** Reads one PS4's; what is shown stays when it can't be read. The PS4 is not asked. */
export function loadKeptPlay(addr: string): Promise<void> {
  const running = loading.get(addr);
  if (running) return running;
  const before = changes.get(addr);
  const p = playHistory(addr, {}, { quiet: true })
    .then((h) => {
      if (changes.get(addr) !== before) return;
      put(addr, {
        titles: Object.fromEntries(h.titles.map((t) => [t.titleId, { secs: t.secs, total: t.total, chosen: t.chosen }])),
        canSet: h.canSet,
      });
    })
    .catch(() => undefined)
    .finally(() => loading.delete(addr));
  loading.set(addr, p);
  return p;
}

/** Sets a game's whole play time (seconds), everywhere it is shown; null: what was counted. */
export async function saveKeptTotal(addr: string, titleId: string, secs: number | null): Promise<void> {
  const set = await setPlayTotal(addr, titleId, secs);
  changed(addr);
  const was = useKeptPlayStore.getState().byConsole[addr];
  const counted = was?.titles[titleId]?.secs ?? 0;
  put(addr, { titles: { ...was?.titles, [titleId]: { secs: counted, ...set } }, canSet: true });
}

/** The play time was reset. */
export function forgetKeptPlay(addr: string): void {
  changed(addr);
  const was = useKeptPlayStore.getState().byConsole[addr];
  put(addr, { titles: {}, canSet: was?.canSet ?? false });
}

/** The time to show: as set, else the longer of what the engine and this device saw (either may have started later). */
export function shownSeconds(kept: KeptTitle | undefined, seen: number | undefined): number {
  if (kept?.chosen) return kept.total;
  return Math.max(kept?.total ?? 0, seen ?? 0);
}

/** What this device saw played with the time to show; a game only the engine knows has `lastSeen` 0. */
export function mergePlayed(seen: Record<string, Played> | undefined, kept: KeptPlay | undefined): Record<string, Played> {
  const out: Record<string, Played> = { ...seen };
  for (const [id, k] of Object.entries(kept?.titles ?? {})) {
    out[id] = { seconds: shownSeconds(k, seen?.[id]?.seconds), lastSeen: seen?.[id]?.lastSeen ?? 0 };
  }
  return out;
}

/** The play time of the games on a PS4, read again each time this device adds to its own. */
export function usePlayed(addr: string | null | undefined): Record<string, Played> {
  const seen = usePlayTime((s) => (addr ? s.byConsole[addr] : undefined));
  const kept = useKeptPlayStore((s) => (addr ? s.byConsole[addr] : undefined));
  useEffect(() => {
    if (addr) void loadKeptPlay(addr);
  }, [addr, seen]);
  return useMemo(() => mergePlayed(seen, kept), [seen, kept]);
}
