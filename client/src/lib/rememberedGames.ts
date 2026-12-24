/**
 * What each PS4 had installed when it last answered, kept on this device: with the PS4 off, Games
 * shows it instead of nothing. Only what the grid needs, for the consoles seen last.
 */
import { parseGame, type Game } from "../api/engine";
import { safeGetItem, safeSetItem } from "./safeStorage";

const KEY = "ps4upload.games.last.v1";
const CONSOLES_MAX = 6;

interface Kept {
  at: number;
  /** As the engine writes a game (parseGame reads it back), add-ons left out. */
  games: Record<string, unknown>[];
}

function load(): Record<string, Kept> {
  try {
    const v = JSON.parse(safeGetItem(KEY) ?? "{}") as unknown;
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, Kept>) : {};
  } catch {
    return {};
  }
}

export function rememberGames(addr: string, games: readonly Game[], now = Date.now()): void {
  const all = load();
  all[addr] = {
    at: now,
    games: games.map((g) => ({
      title_id: g.titleId,
      name: g.name,
      content_id: g.contentId,
      version: g.version,
      kind: g.kind,
      size: g.size,
      installed_at: g.installedAt,
      location: g.location,
    })),
  };
  const kept = Object.entries(all)
    .sort((a, b) => (b[1].at ?? 0) - (a[1].at ?? 0))
    .slice(0, CONSOLES_MAX);
  safeSetItem(KEY, JSON.stringify(Object.fromEntries(kept)));
}

export function rememberedGames(addr: string): { at: number; games: Game[] } | null {
  const k = load()[addr];
  if (!k || typeof k.at !== "number" || !Array.isArray(k.games)) return null;
  const games = k.games.map(parseGame).filter((g): g is Game => g !== null);
  return games.length > 0 ? { at: k.at, games } : null;
}
