/**
 * How the Games grid is looked at: its search, filters, sort and view. Kept while the app is open;
 * the sort and the view are kept on this device.
 */
import { create } from "zustand";
import { GAMES_SORTS, type ConsoleFilter, type GamesFilter, type GamesKind, type GamesSort } from "../lib/collectionView";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

const SORT_KEY = "ps4upload.games.sort.v1";
/** Covers or a table (the Collection's setting before Games was one grid). */
const VIEW_KEY = "ps4upload.collection.view.v1";

export interface GamesView {
  search: string;
  filter: GamesFilter;
  kind: GamesKind;
  consoleFilter: ConsoleFilter;
  sort: GamesSort;
  view: "grid" | "table";
  /** The Hidden chip: only the titles in state/hiddenGames show. For this session. */
  showHidden: boolean;
}

interface GamesViewState extends GamesView {
  set: (next: Partial<GamesView>) => void;
}

export const useGamesView = create<GamesViewState>((set) => ({
  search: "",
  filter: "all",
  kind: "all",
  consoleFilter: "any",
  showHidden: false,
  sort: GAMES_SORTS.find((s) => s === safeGetItem(SORT_KEY)) ?? "title-asc",
  view: safeGetItem(VIEW_KEY) === "table" ? "table" : "grid",
  set: (next) => {
    if (next.sort) safeSetItem(SORT_KEY, next.sort);
    if (next.view) safeSetItem(VIEW_KEY, next.view === "table" ? "table" : "covers");
    set(next);
  },
}));
