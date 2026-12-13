/**
 * The order several packages go on the install list in: games first, then updates, then add-ons,
 * so nothing is refused because its game comes later. Pure; lib/installOrder.test.ts covers it.
 */
import type { LibraryKind, PreflightItem } from "../api/engine";
import { packageName } from "./install";

/** What is known of one package; nothing when it could not be read. */
export interface OrderFacts {
  kind?: LibraryKind;
  titleId?: string;
  version?: string;
}

const RANK: Record<LibraryKind, number> = { game: 0, update: 1, addon: 2, other: 3 };

/** A whole game whose file name says it is a backport goes after the game it is for. */
const isBackport = (path: string) => /back[\s._-]*port/i.test(packageName(path));

const compare = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });

/** `paths` in install order: games (a backport after the others), updates oldest first, add-ons,
 *  each by name. One that could not be read goes last: its kind is not guessed. */
export function installOrder(paths: readonly string[], factsOf: (path: string) => OrderFacts | undefined): string[] {
  return paths
    .map((path) => {
      const f = factsOf(path);
      return { path, f, rank: RANK[f?.kind ?? "other"], later: f?.kind === "game" && isBackport(path) ? 1 : 0 };
    })
    .sort(
      (a, b) =>
        a.rank - b.rank ||
        a.later - b.later ||
        (a.rank === RANK.update && a.f?.titleId === b.f?.titleId ? compare(a.f?.version ?? "", b.f?.version ?? "") : 0) ||
        compare(packageName(a.path), packageName(b.path)),
    )
    .map((x) => x.path);
}

/** [`installOrder`] of what the checks before an install read. */
export function checkedOrder(paths: readonly string[], items: readonly PreflightItem[]): string[] {
  const byPath = new Map(items.map((i) => [i.path, i.pkg ?? undefined]));
  return installOrder(paths, (p) => byPath.get(p) ?? byPath.get(p.trim()));
}

/** The whole games that can meet the same game on the PS4: already installed there, or another
 *  package of this list is that game too (a game and its backport). */
export function gamesOverGames(items: readonly PreflightItem[]): { installed: string[]; twice: string[] } {
  const count = new Map<string, number>();
  for (const i of items) if (i.pkg?.kind === "game") count.set(i.pkg.titleId, (count.get(i.pkg.titleId) ?? 0) + 1);
  const games = items.filter((i) => i.pkg?.kind === "game");
  return {
    installed: games
      .filter((i) => i.checks.some((c) => c.check === "installed" && c.state === "warn"))
      .map((i) => i.path),
    twice: games.filter((i) => (count.get(i.pkg?.titleId ?? "") ?? 0) > 1).map((i) => i.path),
  };
}
