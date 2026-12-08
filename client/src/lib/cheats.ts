import type { CheatGame, Transfer } from "../api/engine";

/** The Cheats screen's filter: every game, games with a cheat for the installed version, or
 *  games with a patch. */
export type CheatFilter = "all" | "mine" | "patch";

/** A game has a cheat file for the version installed now. */
export function hasCheatForMyVersion(g: CheatGame): boolean {
  return g.cheats.some((c) => c.matches);
}

/** The games the filter and the search words (name or title ID) let through, in their order. */
export function filterCheatGames(games: CheatGame[], query: string, filter: CheatFilter): CheatGame[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return games.filter((g) => {
    if (filter === "mine" && !hasCheatForMyVersion(g)) return false;
    if (filter === "patch" && !g.patch) return false;
    if (!words.length) return true;
    const hay = `${g.name} ${g.titleId}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/** What the game's cheats badge says: cheats for the installed version, cheats only for other
 *  versions (which ones, oldest first), or no badge (a patch only). */
export type CheatBadge = { kind: "mine" } | { kind: "other"; versions: string[] } | null;

export function cheatBadge(g: CheatGame): CheatBadge {
  if (g.cheats.length === 0) return null;
  if (hasCheatForMyVersion(g)) return { kind: "mine" };
  const versions = [...new Set(g.cheats.map((c) => c.version).filter(Boolean))].sort((a, b) =>
    a.localeCompare(b, undefined, { numeric: true }),
  );
  return { kind: "other", versions };
}

/** The file's name from a path on this computer (either slash). */
export function baseName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/**
 * Wait for transfer `id` to end: its last state ("done", "failed" or "cancelled") and error.
 * `list` reads the engine's transfers (listTransfers); a transfer that is gone from the list
 * counts as failed. `sleep` is for tests.
 */
export async function followTransfer(
  id: string,
  list: () => Promise<Transfer[]>,
  opts: { intervalMs?: number; sleep?: (ms: number) => Promise<void> } = {},
): Promise<{ state: "done" | "failed" | "cancelled"; error?: string; reason?: string }> {
  const sleep = opts.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));
  for (;;) {
    const t = (await list()).find((x) => x.id === id);
    if (!t) return { state: "failed" };
    if (t.state === "done" || t.state === "failed" || t.state === "cancelled")
      return { state: t.state, error: t.error, reason: t.reason };
    await sleep(opts.intervalMs ?? 700);
  }
}
