// The titles left out of the Games grid.
//
// The grid lists everything the PS4 has installed, apps included (a media app, a homebrew
// launcher): people hide what is not a game for them. Kept by title ID (upper-cased), the same
// on every console, and shared like the sidebar's hidden screens (lib/sharedPrefs). Nothing
// changes on the PS4: this only changes what PS4Upload shows.

import { create } from "zustand";

import { registerSettingReload } from "../lib/liveSettings";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

export const HIDDEN_GAMES_KEY = "ps4upload.games.hidden.v1";

const norm = (id: string) => id.trim().toUpperCase();

/** The stored list, cleaned: strings only, upper-cased, once each. */
function load(): string[] {
  const raw = safeGetItem(HIDDEN_GAMES_KEY);
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return [...new Set(parsed.filter((v): v is string => typeof v === "string" && v.trim() !== "").map(norm))];
  } catch {
    return [];
  }
}

interface HiddenGamesState {
  /** Upper-cased title IDs. */
  hidden: string[];
  /** Hide a title, or show it again. */
  toggle: (titleId: string) => void;
  /** Hide (or show) several at once: Select mode's bar. */
  setHidden: (titleIds: readonly string[], hide: boolean) => void;
}

export const useHiddenGamesStore = create<HiddenGamesState>((set) => {
  const save = (hidden: string[]) => {
    safeSetItem(HIDDEN_GAMES_KEY, JSON.stringify(hidden));
    return { hidden };
  };
  return {
    hidden: load(),
    toggle: (titleId) =>
      set((s) => {
        const id = norm(titleId);
        if (!id) return s;
        return save(s.hidden.includes(id) ? s.hidden.filter((x) => x !== id) : [...s.hidden, id]);
      }),
    setHidden: (titleIds, hide) =>
      set((s) => {
        const ids = new Set(titleIds.map(norm).filter((id) => id !== ""));
        return save(
          hide ? [...s.hidden, ...[...ids].filter((id) => !s.hidden.includes(id))] : s.hidden.filter((x) => !ids.has(x)),
        );
      }),
  };
});

// A change synced from another device shows at once (lib/liveSettings).
registerSettingReload([HIDDEN_GAMES_KEY], () => useHiddenGamesStore.setState({ hidden: load() }));
