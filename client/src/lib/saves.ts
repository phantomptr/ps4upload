import type { Ps4User, SaveEntry, SaveTitle, SaveVersion, Transfer } from "../api/engine";
import { sameHost, stampToDate } from "./autoBackup";

/** A game's saves for every PS4 user together: a backup copies all of them. */
export interface SaveGroup {
  titleId: string;
  size: number;
  saves: (SaveEntry & { user: string })[];
  /** When the newest of its saves changed, in seconds since 1970 (left out when not known). */
  changed?: number;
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
    for (const s of t.saves) {
      g.saves.push({ ...s, user: t.user });
      if (s.mtime && s.mtime > (g.changed ?? 0)) g.changed = s.mtime;
    }
  }
  return [...byId.values()];
}

/** A PS4 user's save folder (eight hex digits) as a person knows it: the user's name, or the
 *  folder's own when no user of the PS4 has it. */
export function saveUserName(users: readonly Ps4User[], folder: string): string {
  const id = parseInt(folder, 16);
  return users.find((u) => u.userId === id)?.name || folder;
}

/** The games to show: those with saves of `user` ("" for any), whose name or title ID has every
 *  word of `query`. */
export function filterSaves(
  groups: readonly SaveGroup[],
  query: string,
  user: string,
  nameOf: (titleId: string) => string | undefined,
): SaveGroup[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return groups.filter((g) => {
    if (user && !g.saves.some((s) => s.user === user)) return false;
    const hay = `${nameOf(g.titleId) ?? ""} ${g.titleId}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/** When each game was last backed up from the PS4 at `addr` (milliseconds), by title ID. The
 *  copies a restore makes first do not count: they are the saves it replaced. */
export function lastBackups(backups: readonly SaveVersion[], addr: string): Map<string, number> {
  const out = new Map<string, number>();
  for (const b of backups) {
    if (b.beforeRestore || (b.console && !sameHost(b.console, addr))) continue;
    const at = stampToDate(b.created)?.getTime();
    if (at !== undefined && at > (out.get(b.titleId) ?? 0)) out.set(b.titleId, at);
  }
  return out;
}

/** Where the last backup of a game went on this computer (localStorage key). */
export function lastBackupKey(titleId: string): string {
  return `ps4upload.saves.lastBackup.${titleId}`;
}

/** Where the folder window opens to pick a backup to restore: the game's last backup, else the
 *  game's folder under the last place backups went (`<dest>/<title>`), else nowhere in
 *  particular. */
export function restoreStartFolder(
  titleId: string,
  lastBackup: string | null | undefined,
  lastDest: string | null | undefined,
): string | undefined {
  if (lastBackup) return lastBackup;
  if (!lastDest) return undefined;
  const sep = lastDest.includes("\\") && !lastDest.includes("/") ? "\\" : "/";
  return lastDest.replace(/[\\/]+$/, "") + sep + titleId;
}

/** How a restore's uploads are going. */
export type RestoreProgress =
  | { state: "running"; done: number; total: number; bytesDone: number; bytesTotal: number }
  | { state: "done" }
  | { state: "failed"; errors: string[] };

/** Where a restore stands from its upload ids and the engine's transfer list: running while any
 *  is queued or running; then done, or failed when any failed, was cancelled or is gone from the
 *  list. `errors` holds the transfers' own words, each once. */
export function restoreProgress(
  ids: string[],
  transfers: (Pick<Transfer, "id" | "state" | "error"> &
    Partial<Pick<Transfer, "bytesDone" | "bytesTotal">>)[],
): RestoreProgress {
  const byId = new Map(transfers.map((t) => [t.id, t]));
  let done = 0;
  let bytesDone = 0;
  let bytesTotal = 0;
  let failed = false;
  let open = false;
  const errors: string[] = [];
  for (const id of ids) {
    const t = byId.get(id);
    if (!t) {
      failed = true;
      continue;
    }
    bytesDone += t.bytesDone ?? 0;
    bytesTotal += t.bytesTotal ?? 0;
    if (t.state === "done") done++;
    // A paused upload goes on when resumed.
    else if (t.state === "queued" || t.state === "running" || t.state === "paused") open = true;
    else {
      failed = true;
      if (t.error && !errors.includes(t.error)) errors.push(t.error);
    }
  }
  if (open) return { state: "running", done, total: ids.length, bytesDone, bytesTotal };
  return failed ? { state: "failed", errors } : { state: "done" };
}
