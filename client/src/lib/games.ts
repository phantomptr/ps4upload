import type { Game } from "../api/engine";

export type GameKindFilter = "all" | "game" | "app";
export type GameSort = "newest" | "name" | "size";

/** The games that match the search words (name, title id or content id) and the kind filter. */
export function filterGames(games: Game[], query: string, kind: GameKindFilter): Game[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return games.filter((g) => {
    if (kind !== "all" && g.kind !== kind) return false;
    if (!words.length) return true;
    const hay = `${g.name} ${g.titleId} ${g.contentId}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/** A sorted copy: newest install first, by name (A to Z), or biggest first. */
export function sortGames(games: Game[], sort: GameSort, locale?: string): Game[] {
  const byName = (a: Game, b: Game) =>
    a.name.localeCompare(b.name, locale, { sensitivity: "base", numeric: true }) ||
    a.titleId.localeCompare(b.titleId);
  const out = [...games];
  switch (sort) {
    case "name":
      out.sort(byName);
      break;
    case "size":
      out.sort((a, b) => b.size - a.size || byName(a, b));
      break;
    case "newest":
      // "YYYY-MM-DD HH:MM:SS" sorts as text; unknown dates go last.
      out.sort((a, b) => {
        if (a.installedAt === b.installedAt) return byName(a, b);
        if (!a.installedAt) return 1;
        if (!b.installedAt) return -1;
        return a.installedAt < b.installedAt ? 1 : -1;
      });
      break;
  }
  return out;
}

/** Up to two letters for a tile without an icon: "The Last Guardian" → "TL", "Spotify" → "SP". */
export function initials(name: string): string {
  const words = (name.match(/[\p{L}\p{N}]+/gu) ?? []).map((w) => Array.from(w));
  const [first, second] = words;
  if (!first) return "?";
  const letters = second ? [first[0], second[0]] : first.slice(0, 2);
  return letters.join("").toUpperCase();
}

/** "2026-01-15 08:12:34" (the PS4's local time) in the user's language; the text as it is when
 *  it isn't a date. */
export function formatInstalled(s: string, locale?: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?/.exec(s);
  if (!m) return s;
  const d = new Date(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +(m[6] ?? 0));
  if (Number.isNaN(d.getTime())) return s;
  try {
    return d.toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" });
  } catch {
    return s;
  }
}
