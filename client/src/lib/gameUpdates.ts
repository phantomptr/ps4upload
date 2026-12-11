/** The updates of installed games (Clean Up): which games have one on a drive, and how big it is. */
import { EngineError, listDir, type Game } from "../api/engine";

export interface GameUpdate {
  titleId: string;
  name: string;
  /** The version the game runs with it. */
  version: string;
  bytes: number;
}

/** Where the PS4 keeps updates: its own storage, and extended storage. */
const PLACES = ["/user/patch", "/mnt/ext0/user/patch", "/mnt/ext1/user/patch"];
const AT_ONCE = 4;

/** Folders the PS4 doesn't have (no update, no extended storage) are simply empty. */
async function names(addr: string, path: string): Promise<{ name: string; kind: string; size: number }[]> {
  try {
    return (await listDir(addr, path, 0, 256, { quiet: true })).entries;
  } catch (e) {
    if (e instanceof EngineError && e.kind === "http" && e.status !== undefined && e.status < 500) return [];
    throw e;
  }
}

/** The updates on the PS4 of the games in `games`, largest first. */
export async function findGameUpdates(addr: string, games: readonly Game[], list = names): Promise<GameUpdate[]> {
  const byId = new Map(games.map((g) => [g.titleId, g]));
  const folders: { game: Game; path: string }[] = [];
  for (const place of PLACES) {
    for (const e of await list(addr, place)) {
      const game = e.kind === "dir" ? byId.get(e.name) : undefined;
      if (game) folders.push({ game, path: `${place}/${e.name}` });
    }
  }
  const out = new Map<string, GameUpdate>();
  let at = 0;
  const work = async () => {
    for (let i = at++; i < folders.length; i = at++) {
      const { game, path } = folders[i];
      const bytes = (await list(addr, path)).reduce((n, f) => (f.kind === "file" ? n + f.size : n), 0);
      if (bytes <= 0) continue;
      const was = out.get(game.titleId);
      out.set(game.titleId, {
        titleId: game.titleId,
        name: game.name || game.titleId,
        version: game.version,
        bytes: (was?.bytes ?? 0) + bytes,
      });
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  return [...out.values()].sort((a, b) => b.bytes - a.bytes || a.name.localeCompare(b.name));
}
