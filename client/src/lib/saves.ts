import type { SaveEntry, SaveTitle, Transfer } from "../api/engine";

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
