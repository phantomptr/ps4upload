/**
 * The Games screen's tabs, in its address (`/games?tab=…`): what the PS4 has (the default), the
 * Collection (every game you have, grouped) and the Library (the packages in your folders). The
 * old addresses of those screens open the matching tab (App.tsx), so saved links keep working.
 */
export type GamesTab = "ps4" | "collection" | "library";

export const GAMES_TABS: readonly GamesTab[] = ["ps4", "collection", "library"];

/** The tab an address names; anything else is the PS4's games. */
export function gamesTabOf(value: string | null | undefined): GamesTab {
  return GAMES_TABS.includes(value as GamesTab) ? (value as GamesTab) : "ps4";
}

/** The address of a tab: the PS4's games are plain `/games`. */
export function gamesTabLink(tab: GamesTab): string {
  return tab === "ps4" ? "/games" : `/games?tab=${tab}`;
}

/** The address of a game's page. */
export function gamePageLink(titleId: string): string {
  return `/games/${encodeURIComponent(titleId)}`;
}
