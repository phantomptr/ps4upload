// Share's rules without React: what POST /api/share gets from the panel's choices, and which
// captures and saves are a game's. The engine checks everything again.

import type { Capture, CheatGame, SaveTitle } from "../../api/engine";
import type { ShareCreate, ShareItemSpec } from "../../api/share";
import { readControls, type GameControls } from "../../lib/gameControls";
import { safeGetItem, safeSetItem } from "../../lib/safeStorage";

/** How long a link works: 1 hour, 24 hours (the default), 7 days. */
export const EXPIRY_CHOICES = [3600, 24 * 3600, 7 * 24 * 3600] as const;
export const DEFAULT_EXPIRY = 24 * 3600;
export const NOTE_MAX = 2000;
/** Captures in one share, at most (the engine's limit). */
export const MEDIA_MAX = 500;

const NAME_KEY = "ps4upload.share_name.v1";

/** The name a friend sees, as last typed on this device. */
export function savedShareName(): string {
  return safeGetItem(NAME_KEY) ?? "";
}

export function saveShareName(name: string): void {
  safeSetItem(NAME_KEY, name.trim().slice(0, 40));
}

/** What the panel's choices are. */
export interface ShareChoices {
  from: string;
  title: string;
  titleId: string;
  /** The PS4's address. */
  addr: string;
  /** Users whose saves go. */
  saves: string[];
  /** Captures on the PS4. */
  media: string[];
  /** Cheat and patch files, by name. */
  cheats: string[];
  /** The game's controls on this device, to share them. */
  controls?: GameControls | null;
  note: string;
  expiresInS: number;
  oneUse: boolean;
}

/** POST /api/share's body for the choices. */
export function createBody(c: ShareChoices): ShareCreate {
  const items: ShareItemSpec[] = [];
  for (const user of c.saves) items.push({ kind: "save", console: c.addr, user });
  if (c.media.length > 0) items.push({ kind: "media", console: c.addr, paths: c.media.slice(0, MEDIA_MAX) });
  if (c.cheats.length > 0) items.push({ kind: "cheats", console: c.addr, paths: c.cheats });
  if (c.controls && c.titleId) items.push({ kind: "controls", data: { title_id: c.titleId, game: c.controls } });
  const note = c.note.trim().slice(0, NOTE_MAX);
  if (note) items.push({ kind: "note", text: note });
  return {
    from: c.from.trim() || undefined,
    title: c.title,
    title_id: c.titleId || undefined,
    expires_in_s: c.expiresInS,
    one_use: c.oneUse,
    items,
  };
}

/** A game's captures: the PS4 files them in a folder per game (its name, or its title ID). */
export function mediaOf(captures: Capture[], titleId: string, title: string): Capture[] {
  const tid = titleId.toLowerCase();
  const name = title.trim().toLowerCase();
  return captures.filter((c) => {
    const g = c.game.trim().toLowerCase();
    return !!g && (g === tid || g === name);
  });
}

/** A game's whole saves, one entry per user: half a save (no key) can't be shared. */
export function savesOf(titles: SaveTitle[], titleId: string): SaveTitle[] {
  return titles.filter((t) => t.titleId === titleId && t.saves.some((s) => s.complete));
}

/** A game's cheat and patch files, by name. */
export function cheatsOf(games: CheatGame[], titleId: string): string[] {
  const g = games.find((x) => x.titleId === titleId);
  if (!g) return [];
  return [...g.cheats.map((c) => c.file), ...(g.patch ? [`${titleId}.xml`] : [])];
}

export function mediaCounts(captures: Capture[]): { shots: number; clips: number } {
  const clips = captures.filter((c) => c.kind === "video").length;
  return { shots: captures.length - clips, clips };
}

/** What is left of a link's life. */
export function timeLeft(seconds: number): { h: number; m: number } {
  const s = Math.max(0, Math.floor(seconds));
  return { h: Math.floor(s / 3600), m: Math.floor((s % 3600) / 60) };
}

/** Whole percent of a transfer, 0 when nothing is known. */
export function percent(done: number, total: number): number {
  if (!total || total <= 0) return 0;
  return Math.max(0, Math.min(100, Math.floor((done / total) * 100)));
}

/** A friend's controls (controls.json), or null when it is not the shape this app writes: it
 *  comes from someone else's app, so it is never used as it came. */
export function readSharedControls(v: unknown): { titleId: string | null; game: GameControls } | null {
  const isRecord = (x: unknown): x is Record<string, unknown> => typeof x === "object" && x !== null && !Array.isArray(x);
  if (!isRecord(v) || !isRecord(v.game)) return null;
  const tid = v.title_id;
  if (tid != null && typeof tid !== "string") return null;
  return {
    // Only a real title ID picks the game they go to.
    titleId: typeof tid === "string" && /^[A-Za-z]{4}\d{5}$/.test(tid) ? tid.toUpperCase() : null,
    game: readControls(v.game),
  };
}
