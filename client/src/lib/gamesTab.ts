/**
 * Games is one grid. Links to the tabs it had still work: `?tab=ps4` (what the PS4 has) opens it
 * filtered to the games on the PS4, `?tab=collection` and `?tab=library` open it whole.
 * `?console=<filter>` sets a grid filter by name, `?sort=<sort>` its order for this visit.
 */
import { consoleFilterOf, GAMES_SORTS, type ConsoleFilter, type GamesSort } from "./collectionView";

const OLD_TABS = ["ps4", "collection", "library", "ready", "all", "files"];

export function legacyGamesLink(params: URLSearchParams): {
  /** The grid filter to set, or null to leave it. */
  filter: ConsoleFilter | null;
  sort: GamesSort | null;
  /** The link carries params to put away once handled. */
  strip: boolean;
} {
  const tab = params.get("tab");
  const known = tab !== null && OLD_TABS.includes(tab);
  const filter =
    params.get("unplayed") === "1"
      ? "unplayed"
      : tab === "ps4" || tab === "ready"
        ? "installed"
        : known
          ? "any"
          : consoleFilterOf(params.get("console"));
  const sort = GAMES_SORTS.find((s) => s === params.get("sort")) ?? null;
  return { filter, sort, strip: known || params.has("unplayed") || params.has("console") || params.has("sort") };
}

/** The Games screen's address. */
export const GAMES_LINK = "/games";

/** The installed games, the largest first: to find what to uninstall. */
export const LARGEST_GAMES_LINK = "/games?console=installed&sort=size-desc";
/** The same, only those never seen running. */
export const LARGEST_UNPLAYED_LINK = "/games?console=unplayed&sort=size-desc";

/** The address of a game's page. */
export function gamePageLink(titleId: string): string {
  return `/games/${encodeURIComponent(titleId)}`;
}
