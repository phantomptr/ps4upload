/** Match another PS4: what the pane works out from the engine's comparison. Pure. */
import type { MatchGame, MatchPart, MatchResult, MatchSave } from "../api/consoleMatch";
import type { CollectionTitle } from "../api/collection";
import { hasFullCopy } from "./spacePlan";

/** Why a game has to be installed again, as an i18n key. */
export function whyKey(why: string): string {
  switch (why) {
    case "locked":
      return "match_why_locked";
    case "not_found":
      return "match_why_not_found";
    case "firmware":
      return "match_why_firmware";
    default:
      return "match_why_unreadable";
  }
}

/** Whether the picked games fit on the other PS4 together. What it didn't say counts as no room:
 *  nothing is sent before the space is known. */
export function roomFor(games: readonly MatchGame[], free: number | null): { need: number; fits: boolean } {
  const need = games.reduce((n, g) => n + g.size, 0);
  return { need, fits: free !== null && need <= free };
}

/** What a package is called on the install list: its game, and what it is when it isn't the game. */
export function partLabel(game: Pick<MatchGame, "name">, part: MatchPart, words: { update: string; addon: string }): string {
  if (part.kind === "game") return game.name;
  if (part.kind === "update") return `${game.name} · ${words.update} ${part.version}`.trim();
  return `${game.name} · ${part.title || words.addon}`;
}

/** The packages of the person's own to install `titleId` again: what the Collection says to install
 *  next on that PS4, when it has the whole game. */
export function ownCopy(titles: readonly CollectionTitle[], titleId: string): string[] {
  const t = titles.find((x) => x.titleId === titleId);
  return t && hasFullCopy(t) ? t.installNext : [];
}

export const savesOf = (r: Pick<MatchResult, "saves">, state: MatchSave["state"]): MatchSave[] =>
  r.saves.filter((s) => s.state === state);

export const saveKey = (s: Pick<MatchSave, "titleId" | "user">): string => `${s.titleId}/${s.user}`;
