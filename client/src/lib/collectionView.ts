/**
 * The Games grid's filtering, searching and sorting, and joining what is on this computer with
 * what the PS4 has. Pure (lib/collectionView.test.ts).
 */
import type { CollectionCopy, CollectionTitle } from "../api/collection";
import type { Game } from "../api/engine";
import { firmwareTooOld } from "./packageInfo";

/** One game of the grid. */
export interface GridGame extends CollectionTitle {
  /** Stable: the title ID, or the path of a package that names none. */
  key: string;
  /** On the PS4 with no package here. */
  onlyOnPs4: boolean;
}

export type GamesFilter = "all" | "duplicates" | "cheats" | "pkg" | "folder";
export const GAMES_FILTERS: readonly GamesFilter[] = ["all", "duplicates", "cheats", "pkg", "folder"];

/** Games, or the apps on the PS4. */
export type GamesKind = "all" | "game" | "app";

export type GamesSort =
  | "title-asc"
  | "title-desc"
  | "id-asc"
  | "id-desc"
  | "added-desc"
  | "added-asc"
  | "size-desc"
  | "size-asc"
  | "locations-desc"
  | "played-desc";
export const GAMES_SORTS: readonly GamesSort[] = [
  "title-asc",
  "title-desc",
  "id-asc",
  "id-desc",
  "added-desc",
  "added-asc",
  "size-desc",
  "size-asc",
  "locations-desc",
  "played-desc",
];

/** What a game is to the selected PS4. `addons`: installed, and this computer has a newer update
 *  or add-ons it lacks; `unplayed`: installed and never seen played. */
export type ConsoleFilter = "any" | "installed" | "missing" | "addons" | "firmware" | "unplayed";
export const CONSOLE_FILTERS: readonly ConsoleFilter[] = ["any", "installed", "missing", "addons", "firmware", "unplayed"];

/** A console filter by name, for links; anything unknown is null. */
export function consoleFilterOf(v: string | null | undefined): ConsoleFilter | null {
  return CONSOLE_FILTERS.find((f) => f === v) ?? null;
}

/** What the filters and sorts look at beyond the games themselves. */
export interface GamesContext {
  /** Title IDs there are cheats for; null until read. */
  cheatIds?: ReadonlySet<string> | null;
  /** The PS4's firmware ("9.00"), when known. */
  firmware?: string;
  /** When a game was last seen being played (ms). */
  lastPlayed?: (titleId: string) => number | undefined;
  /** Seconds a game was seen played. */
  playSeconds?: (titleId: string) => number | undefined;
  /** The PS4's games were read. */
  ps4: boolean;
}

/** The games of the PS4 (`games`: its list, null until read) and of this computer (`titles`),
 *  each once. */
export function gridGames(titles: readonly CollectionTitle[], games: readonly Game[] | null): GridGame[] {
  const byId = new Map((games ?? []).map((g) => [g.titleId, g]));
  const out: GridGame[] = [];
  const have = new Set<string>();
  for (const t of titles) {
    const key = t.titleId || t.copies[0]?.path || t.name;
    if (have.has(key)) continue;
    have.add(key);
    const g = t.titleId ? byId.get(t.titleId) : undefined;
    const installed = t.installed ?? (g ? installedOf(g) : undefined);
    out.push({
      ...t,
      key,
      kind: g?.kind ?? t.kind,
      ...(installed ? { installed } : {}),
      onlyOnPs4: t.copies.length === 0,
    });
  }
  for (const g of games ?? []) {
    if (have.has(g.titleId)) continue;
    have.add(g.titleId);
    out.push({
      key: g.titleId,
      titleId: g.titleId,
      name: g.name || g.titleId,
      kind: g.kind,
      state: "on_ps4_only",
      installed: installedOf(g),
      newestVersion: "",
      hasPackageIcon: false,
      copies: [],
      addOns: [],
      missingAddOns: 0,
      size: 0,
      reclaimable: 0,
      installNext: [],
      installNextSize: 0,
      onlyOnPs4: true,
    });
  }
  return out;
}

function installedOf(g: Game): NonNullable<CollectionTitle["installed"]> {
  return {
    version: g.version,
    location: g.location,
    size: g.size,
    addOns: g.addOns.length,
    contentId: g.contentId,
    installedAt: g.installedAt,
  };
}

/** More than one full copy of the same package is here. */
export function isDuplicate(t: CollectionTitle): boolean {
  return t.copies.some((c) => c.extra === "same");
}

/** Full copies of the game. */
export function gameCopies(t: CollectionTitle): CollectionCopy[] {
  return t.copies.filter((c) => c.kind === "game" || c.kind === "other");
}

/** Its updates and add-ons here. */
export function addOnCount(t: CollectionTitle): number {
  return t.copies.filter((c) => c.kind === "update" || c.kind === "addon").length;
}

/** The newer update here for an installed game: its version, or null. */
export function updateFor(t: CollectionTitle): string | null {
  if (!t.installed) return null;
  const c = t.copies.find((x) => x.kind === "update" && x.onPs4 === "newer" && !x.extra && !x.folder);
  return c ? c.version : null;
}

/** The room it takes: the packages here, else what it takes on the PS4. */
export function sizeOf(t: CollectionTitle): number {
  return t.copies.length > 0 ? t.size : (t.installed?.size ?? 0);
}

/** The firmware the game asks for when it is newer than the PS4's ("11.00"), else null. The copy
 *  of the game that asks for the least counts. */
export function firmwareShortfall(t: CollectionTitle, firmware: string | undefined): string | null {
  const games = t.copies.filter((c) => c.kind === "game");
  if (!firmware || games.length === 0) return null;
  let need: string | null = null;
  for (const c of games) {
    if (firmwareTooOld(c.systemVer, firmware) !== true) return null;
    if (need === null || firmwareTooOld(need, c.systemVer) === false) need = c.systemVer;
  }
  return need;
}

/** When it came here: the newest of its files here, else when it was installed (ms; 0 unknown). */
export function addedAt(t: CollectionTitle): number {
  const here = Math.max(0, ...t.copies.map((c) => c.modified ?? 0));
  if (here > 0) return here * 1000;
  const m = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})/.exec(t.installed?.installedAt ?? "");
  return m ? new Date(+m[1], +m[2] - 1, +m[3], +m[4], +m[5]).getTime() : 0;
}

export function matchesFilter(t: CollectionTitle, f: GamesFilter, ctx: Pick<GamesContext, "cheatIds">): boolean {
  switch (f) {
    case "all":
      return true;
    case "duplicates":
      return isDuplicate(t);
    case "cheats":
      return !!t.titleId && !!ctx.cheatIds?.has(t.titleId);
    default:
      return t.copies.some((c) => !!c.folder === (f === "folder"));
  }
}

export function matchesConsole(t: CollectionTitle, f: ConsoleFilter, ctx: GamesContext): boolean {
  if (f === "any" || !ctx.ps4) return true;
  if (f === "firmware") return firmwareShortfall(t, ctx.firmware) !== null;
  const has = !!t.installed;
  if (f === "installed") return has;
  if (f === "missing") return !has;
  if (f === "unplayed") return has && !((ctx.playSeconds?.(t.titleId) ?? 0) > 0);
  return has && (updateFor(t) !== null || t.missingAddOns > 0);
}

/** Every word of the search is in its name, title ID, content IDs, file names or paths. */
export function matchesSearch(t: CollectionTitle, query: string): boolean {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = [t.name, t.titleId, t.installed?.contentId ?? "", ...t.copies.flatMap((c) => [c.title, c.contentId, c.path])]
    .join(" ")
    .toLowerCase();
  return words.every((w) => hay.includes(w));
}

export interface GamesQuery {
  search: string;
  filter: GamesFilter;
  kind: GamesKind;
  sort: GamesSort;
  console: ConsoleFilter;
}

export function viewGames(games: readonly GridGame[], q: GamesQuery, ctx: GamesContext, locale?: string): GridGame[] {
  const byTitle = (a: GridGame, b: GridGame) =>
    a.name.localeCompare(b.name, locale, { sensitivity: "base", numeric: true }) || a.key.localeCompare(b.key);
  const compare = (a: GridGame, b: GridGame): number => {
    switch (q.sort) {
      case "title-asc":
        return byTitle(a, b);
      case "title-desc":
        return -byTitle(a, b);
      case "id-asc":
        return a.titleId.localeCompare(b.titleId) || byTitle(a, b);
      case "id-desc":
        return b.titleId.localeCompare(a.titleId) || byTitle(a, b);
      case "added-desc":
        return addedAt(b) - addedAt(a) || byTitle(a, b);
      case "added-asc":
        return addedAt(a) - addedAt(b) || byTitle(a, b);
      case "size-desc":
        return sizeOf(b) - sizeOf(a) || byTitle(a, b);
      case "size-asc":
        return sizeOf(a) - sizeOf(b) || byTitle(a, b);
      case "locations-desc":
        return b.copies.length - a.copies.length || byTitle(a, b);
      case "played-desc":
        // Never seen played goes last, by title.
        return (ctx.lastPlayed?.(b.titleId) ?? 0) - (ctx.lastPlayed?.(a.titleId) ?? 0) || byTitle(a, b);
    }
  };
  // What a filter goes by is not known (the PS4's firmware while it is off, the cheat lists until they
  // are read): it narrows nothing, instead of emptying the grid.
  const filter = q.filter === "cheats" && !ctx.cheatIds ? "all" : q.filter;
  const on = q.console === "firmware" && !ctx.firmware ? "any" : q.console;
  return games
    .filter(
      (g) =>
        (q.kind === "all" || g.kind === q.kind) &&
        matchesFilter(g, filter, ctx) &&
        matchesConsole(g, on, ctx) &&
        matchesSearch(g, q.search),
    )
    .sort(compare);
}

/** How many games each filter has, for the chips. */
export function filterCounts(games: readonly GridGame[], ctx: Pick<GamesContext, "cheatIds">): Record<GamesFilter, number> {
  const out = Object.fromEntries(GAMES_FILTERS.map((f) => [f, 0])) as Record<GamesFilter, number>;
  for (const g of games) for (const f of GAMES_FILTERS) if (matchesFilter(g, f, ctx)) out[f] += 1;
  return out;
}

/** How many games each console filter has, and the two halves of `addons`. */
export function consoleCounts(
  games: readonly GridGame[],
  ctx: GamesContext,
): Record<ConsoleFilter, number> & { update: number; dlc: number } {
  const out = { any: games.length, installed: 0, missing: 0, addons: 0, firmware: 0, unplayed: 0, update: 0, dlc: 0 };
  for (const g of games) {
    for (const f of CONSOLE_FILTERS) if (f !== "any" && matchesConsole(g, f, ctx)) out[f] += 1;
    if (updateFor(g) !== null) out.update += 1;
    if (g.installed && g.missingAddOns > 0) out.dlc += 1;
  }
  return out;
}

/** What the grid's numbers say. */
export function gridTotals(games: readonly GridGame[]): {
  games: number;
  apps: number;
  items: number;
  size: number;
  duplicates: number;
  reclaimable: number;
  installedSize: number;
} {
  const out = { games: 0, apps: 0, items: 0, size: 0, duplicates: 0, reclaimable: 0, installedSize: 0 };
  for (const g of games) {
    if (g.kind === "app") out.apps += 1;
    else out.games += 1;
    out.items += g.copies.length;
    out.size += g.size;
    out.reclaimable += g.reclaimable;
    out.installedSize += g.installed?.size ?? 0;
    if (isDuplicate(g)) out.duplicates += 1;
  }
  return out;
}

/** The folders to watch once the ones the Library kept are among them too; null when they all
 *  are already. */
export function mergedFolders(watched: readonly string[], library: readonly string[]): string[] | null {
  const more = library.filter((f) => !watched.includes(f));
  return more.length > 0 ? [...watched, ...more] : null;
}
