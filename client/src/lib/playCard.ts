/**
 * What Stats' play time card says, worked out of what the engine counted (engine play_history.rs):
 * the most played games of all the time or a year, and the last days one by one. Years and days are
 * this device's own, whatever clock the engine's computer has.
 */
import type { PlayHistory } from "../api/engine";

/** Everything there is, or one calendar year. */
export type PlayPeriod = "all" | number;

export interface PlayCard {
  secs: number;
  games: number;
  /** The most played first. `share`: of the most played one's time. */
  top: { titleId: string; name: string; secs: number; share: number }[];
  /** When counting began, when that is after the period did (ms). */
  since: number | null;
}

export interface PlayDay {
  /** The day's start here (ms). */
  day: number;
  secs: number;
  /** The most played first. */
  games: { titleId: string; secs: number }[];
}

/** Shorter than this is a game that was only opened. */
const MIN_SECS = 60;

/** When a period begins and ends (ms); the end is left out for the year still running. */
export function periodRange(period: PlayPeriod, now = new Date()): { from?: number; to?: number } {
  if (period === "all") return {};
  const start = (y: number) => new Date(y, 0, 1).getTime();
  return period === now.getFullYear() ? { from: start(period) } : { from: start(period), to: start(period + 1) };
}

/** The periods offered: everything, this year, and early in a year the one just over. */
export function playPeriods(now = new Date()): PlayPeriod[] {
  const y = now.getFullYear();
  return now.getMonth() <= 1 ? ["all", y, y - 1] : ["all", y];
}

/** Null when nothing was counted in that period. `names`: for the games the engine has none for. */
export function playCard(h: PlayHistory, period: PlayPeriod, names: ReadonlyMap<string, string> = new Map(), rows = 5): PlayCard | null {
  const all = period === "all";
  const titles = h.titles.map((t) => ({ ...t, secs: all ? t.total : t.secs })).filter((t) => t.secs >= MIN_SECS);
  const played = titles
    .map((t) => ({ titleId: t.titleId, name: t.name?.trim() || names.get(t.titleId) || t.titleId, secs: t.secs }))
    .sort((a, b) => b.secs - a.secs || a.name.localeCompare(b.name));
  if (played.length === 0) return null;
  const { from } = periodRange(period);
  return {
    secs: played.reduce((n, t) => n + t.secs, 0),
    games: played.length,
    top: played.slice(0, rows).map((t) => ({ ...t, share: t.secs / played[0].secs })),
    // A time set by hand is from before anything was counted.
    since: !(all && titles.some((t) => t.chosen)) && h.since !== null && (from === undefined || h.since > from) ? h.since : null,
  };
}

/** The last `days` days, oldest first, each with what was played on it. */
export function playDays(h: PlayHistory, days = 30, now = new Date()): PlayDay[] {
  const out = Array.from({ length: days }, (_, i) => ({
    day: new Date(now.getFullYear(), now.getMonth(), now.getDate() - (days - 1 - i)).getTime(),
    by: new Map<string, number>(),
  }));
  for (const { at, secs } of h.hours) {
    // By the middle of the hour: some places are half an hour off, and an hour belongs to one day.
    const d = new Date(at + 1_800_000);
    const day = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
    const into = out.find((o) => o.day === day);
    if (!into) continue;
    for (const [id, s] of Object.entries(secs)) into.by.set(id, (into.by.get(id) ?? 0) + s);
  }
  return out.map(({ day, by }) => {
    const games = [...by].map(([titleId, secs]) => ({ titleId, secs })).sort((a, b) => b.secs - a.secs);
    return { day, secs: games.reduce((n, g) => n + g.secs, 0), games };
  });
}
