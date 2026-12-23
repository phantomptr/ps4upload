import { useEffect, useMemo } from "react";
import { create } from "zustand";

import { listGames, type Game } from "../api/engine";
import type { ActivityEntry } from "../lib/activity";
import { gameOfWork } from "../lib/gameOfWork";
import { rememberedGames } from "../lib/rememberedGames";
import { useInstallQueue } from "../state/installQueue";

/** Each PS4's installed games, read once for every row that shows a job on it (and again after an
 *  install), for their names only. */
const useNames = create<{ byAddr: Record<string, readonly Game[]> }>(() => ({ byAddr: {} }));
const read = new Map<string, number>();

function load(addr: string, changed: number): void {
  if (read.get(addr) === changed) return;
  read.set(addr, changed);
  listGames(addr, false, { quiet: true }).then(
    (games) => useNames.setState((s) => ({ byAddr: { ...s.byAddr, [addr]: games } })),
    // Off or away: the names it had the last time.
    () => {
      const last = rememberedGames(addr);
      if (last) useNames.setState((s) => (s.byAddr[addr] ? s : { byAddr: { ...s.byAddr, [addr]: last.games } }));
    },
  );
}

const NONE: readonly Game[] = [];

/** The game a job is about, for its picture and name, or null. */
export function useWorkGame(entry: Pick<ActivityEntry, "label" | "detail" | "addr"> | null): { titleId: string; name: string } | null {
  const addr = entry?.addr;
  const changed = useInstallQueue((s) => s.gamesChanged);
  useEffect(() => {
    if (addr) load(addr, changed);
  }, [addr, changed]);
  const games = useNames((s) => (addr ? s.byAddr[addr] : undefined)) ?? NONE;
  const label = entry?.label;
  const detail = entry?.detail;
  // Only the texts: a job's progress changes many times a second, its game never does.
  return useMemo(() => (label || detail ? gameOfWork([label, detail], games) : null), [label, detail, games]);
}
