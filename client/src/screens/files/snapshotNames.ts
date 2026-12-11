/** What payload/src/backup.c does, said on the page: older snapshots of a name are deleted
 *  (BACKUPS_KEEP_PER_TAG), and folders deeper than this are left out (BACKUP_MAX_DEPTH). */
export const SNAPSHOTS_KEPT_PER_NAME = 5;
export const SNAPSHOT_MAX_DEPTH = 8;
/** The longest name the helper takes (backup_validate_tag). */
export const SNAPSHOT_NAME_MAX = 32;

/** A name for a snapshot of `path`: its last part and the day ("cheats-2026-12-11"). */
export function snapshotName(path: string, now = new Date()): string {
  const leaf = (path.split("/").filter(Boolean).pop() ?? "").replace(/[^A-Za-z0-9_-]/g, "-") || "snapshot";
  const two = (n: number) => String(n).padStart(2, "0");
  const day = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
  return `${leaf.slice(0, SNAPSHOT_NAME_MAX - day.length - 1)}-${day}`;
}

/** Names for several paths made in one go, no two alike: snapshots of one name push out the oldest. */
export function snapshotNames(paths: readonly string[], now = new Date()): string[] {
  const taken = new Set<string>();
  return paths.map((p) => {
    const base = snapshotName(p, now);
    let name = base;
    for (let n = 2; taken.has(name); n++) name = `${base.slice(0, SNAPSHOT_NAME_MAX - String(n).length - 1)}-${n}`;
    taken.add(name);
    return name;
  });
}

export const validSnapshotName = (tag: string): boolean => /^[A-Za-z0-9_-]{1,32}$/.test(tag);
