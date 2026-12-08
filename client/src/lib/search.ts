/**
 * Search's pure parts (lib/search.test.ts): the games list matched by title or ID on this device,
 * and the words for how a search on the PS4 ended.
 */
import type { Game } from "../api/engine";

/** The games whose name or title ID holds every word typed (letters in any case), best first:
 *  an exact title ID, then a name that starts with what was typed, then the rest by name. */
export function matchGames(games: Game[], query: string): Game[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const words = q.split(/\s+/);
  const hit = games.filter((g) => {
    const hay = `${g.name} ${g.titleId}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
  const rank = (g: Game) =>
    g.titleId.toLowerCase() === q ? 0 : g.name.toLowerCase().startsWith(q) ? 1 : 2;
  return hit.sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
}

export type SearchState = "running" | "done" | "cancelled" | "failed";
export type StoppedBy = "results" | "depth" | "time" | "scanned";

/** The i18n key of the note under ended results, with its params; null when there is none. */
export function endNote(
  state: SearchState,
  stoppedBy: StoppedBy | null,
  found: number,
  scanned: number,
  seconds: number,
): { key: string; params?: Record<string, string | number> } | null {
  if (state === "cancelled") return { key: "search_stopped_by_you" };
  if (state !== "done") return null;
  switch (stoppedBy) {
    case "results":
      return { key: "search_stopped_results", params: { n: found } };
    case "depth":
      return { key: "search_stopped_depth" };
    case "time":
      return { key: "search_stopped_time", params: { seconds } };
    case "scanned":
      return { key: "search_stopped_scanned", params: { n: scanned } };
    default:
      return null;
  }
}

/** Starting folders offered with one tap. */
export const SEARCH_FOLDERS = ["/data", "/user", "/mnt/usb0", "/"] as const;
