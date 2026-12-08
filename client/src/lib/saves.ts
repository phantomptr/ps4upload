import type { SaveEntry, SaveTitle } from "../api/engine";

/** A game's saves for every PS4 user together: a backup copies all of them. */
export interface SaveGroup {
  titleId: string;
  size: number;
  saves: (SaveEntry & { user: string })[];
}

/** One entry per game, in the engine's order, each user's saves in it. */
export function groupSaves(titles: SaveTitle[]): SaveGroup[] {
  const byId = new Map<string, SaveGroup>();
  for (const t of titles) {
    let g = byId.get(t.titleId);
    if (!g) {
      g = { titleId: t.titleId, size: 0, saves: [] };
      byId.set(t.titleId, g);
    }
    g.size += t.size;
    for (const s of t.saves) g.saves.push({ ...s, user: t.user });
  }
  return [...byId.values()];
}
