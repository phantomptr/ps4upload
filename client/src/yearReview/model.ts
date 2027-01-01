// "Play my year": what the slides say, worked out of what the engine counted (play_history.rs). It
// knows which game ran in which hour and for how long, and nothing of single sessions or users.

import { gameBackUrl, gameIconUrl, type PlayHistory } from "../api/engine";
import { playCard } from "../lib/playCard";

export interface YearGame {
  id: string;
  name: string;
  secs: number;
  /** The hours it was first and last played in that year (ms). */
  first?: number;
  last?: number;
  /** Where its square cover and the large picture behind its slide are. */
  cover: string;
  back: string;
}

/** A stretch of play (ms). What is known is how much of an hour was played: it then begins at the
 *  hour and is as long as that. */
export interface Span {
  start: number;
  end: number;
}

export interface YearPatterns {
  month?: { at: number; secs: number };
  day?: { at: number; secs: number };
  /** Days in a row with play, the longest run of them. */
  streak?: { days: number; first: number; last: number };
  /** Seconds played per hour of the day, 24 of them. */
  hours?: number[];
}

export interface YearData {
  year: number;
  totalSecs: number;
  games: number;
  /** The most played first. */
  top: YearGame[];
  /** When the count began, for a year that is only partly known (ms). */
  since: number | null;
  patterns: YearPatterns;
}

export type Slide = { kind: "cover" } | { kind: "game"; game: YearGame; rank: number } | { kind: "patterns" };

const SLIDES_OF_GAMES = 5;

/** The year as the slides show it; null when nothing was counted in it. `h`: that year, with all of
 *  its hours. `names`: for the games the engine has none for. */
export function yearOf(h: PlayHistory, year: number, addr: string, names?: ReadonlyMap<string, string>): YearData | null {
  const card = playCard(h, year, names, SLIDES_OF_GAMES);
  if (!card) return null;
  const spans = h.hours.map(({ at, secs }) => {
    const all = Object.values(secs).reduce((n, s) => n + s, 0);
    return { start: at, end: at + Math.min(3600, all) * 1000 };
  });
  return {
    year,
    totalSecs: card.secs,
    games: card.games,
    since: card.since,
    top: card.top.map((t) => {
      const at = h.hours.filter((x) => (x.secs[t.titleId] ?? 0) > 0).map((x) => x.at);
      return {
        id: t.titleId,
        name: t.name,
        secs: t.secs,
        ...(at.length > 0 && { first: Math.min(...at), last: Math.max(...at) }),
        cover: gameIconUrl(addr, t.titleId),
        back: gameBackUrl(addr, t.titleId),
      };
    }),
    patterns: patternsOf(spans, year),
  };
}

export function slideKey(s: Slide): string {
  return s.kind === "game" ? `game-${s.game.id}` : s.kind;
}

/** The slides there is something to say on, in order. */
export function slidesOf(d: YearData): Slide[] {
  return [
    { kind: "cover" },
    ...d.top.map((game, i) => ({ kind: "game" as const, game, rank: i + 1 })),
    ...(d.patterns.month ? [{ kind: "patterns" as const }] : []),
  ];
}

const dayStart = (ms: number) => {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
};
/** The next day's start: not 24 hours on, when the clocks change. */
const nextDay = (day: number) => {
  const d = new Date(day);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime();
};

/** Less than this in a day is a game that was only opened. */
const MIN_DAY_SECS = 60;

/** Biggest month and day, the longest run of days and the time of day, by this device's clock.
 *  A span over midnight counts for each day what lies in it; what lies outside the year counts
 *  for none of its days. */
export function patternsOf(spans: readonly Span[], year: number): YearPatterns {
  const from = new Date(year, 0, 1).getTime();
  const to = new Date(year + 1, 0, 1).getTime();
  const days = new Map<number, number>();
  const months = new Map<number, number>();
  const hours = new Array<number>(24).fill(0);
  for (const s of spans) {
    let at = Math.max(s.start, from);
    const end = Math.min(s.end, to);
    while (at < end) {
      const d = new Date(at);
      // To the full hour; by elapsed time, which a change of the clocks cannot send backwards.
      const left = 3_600_000 - (d.getMinutes() * 60_000 + d.getSeconds() * 1000 + d.getMilliseconds());
      const day = dayStart(at);
      const until = Math.min(end, at + left, nextDay(day));
      const secs = (until - at) / 1000;
      const month = new Date(d.getFullYear(), d.getMonth(), 1).getTime();
      hours[d.getHours()] += secs;
      days.set(day, (days.get(day) ?? 0) + secs);
      months.set(month, (months.get(month) ?? 0) + secs);
      at = until;
    }
  }
  if (days.size === 0) return {};
  const most = (m: Map<number, number>) => {
    const [at, secs] = [...m].sort((a, b) => b[1] - a[1] || a[0] - b[0])[0];
    return { at, secs };
  };
  return { month: most(months), day: most(days), streak: streakOf(days), hours };
}

function streakOf(days: ReadonlyMap<number, number>): YearPatterns["streak"] {
  let best: YearPatterns["streak"];
  let run: YearPatterns["streak"];
  for (const day of [...days.keys()].sort((a, b) => a - b)) {
    if (days.get(day)! < MIN_DAY_SECS) continue;
    run = run && nextDay(run.last) === day ? { days: run.days + 1, first: run.first, last: day } : { days: 1, first: day, last: day };
    if (!best || run.days > best.days) best = run;
  }
  return best;
}

/** The three hours in a row with the most play in them, as the hours they begin and end at. */
export function usualHours(hours: readonly number[]): { from: number; to: number } | null {
  const sum = (h: number) => hours[h] + hours[(h + 1) % 24] + hours[(h + 2) % 24];
  let best = 0;
  for (let h = 1; h < 24; h++) if (sum(h) > sum(best)) best = h;
  return sum(best) > 0 ? { from: best, to: (best + 3) % 24 } : null;
}
