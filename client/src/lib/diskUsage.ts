/**
 * Disk usage: the pure parts of its screen (lib/diskUsage.test.ts). The engine walks a PS4 folder
 * and answers a tree of folders with their totals, largest first; the screen goes into it.
 */
import type { DuDir, Volume } from "../api/engine";

/** A drive or folder the screen offers to size. `key`/`params` say it in words. */
export interface DriveChoice {
  path: string;
  key: string;
  params?: Record<string, string>;
}

/** The PS4's storage (/user: all of it, /data: the data folder), then each USB drive and
 *  extended storage the PS4 reports. */
export function driveChoices(volumes: Volume[]): DriveChoice[] {
  const out: DriveChoice[] = [
    { path: "/user", key: "storage_internal" },
    { path: "/data", key: "du_drive_data" },
  ];
  const usb = volumes.filter((v) => /^\/mnt\/usb\d+$/.test(v.path)).sort((a, b) => a.path.localeCompare(b.path));
  for (const v of usb) {
    out.push({ path: v.path, key: "storage_usb", params: { n: String(Number(v.path.slice("/mnt/usb".length)) + 1) } });
  }
  for (const v of volumes.filter((v) => /^\/mnt\/ext\d+$/.test(v.path))) {
    out.push({ path: v.path, key: "games_location_extended" });
  }
  return out;
}

/** The folder `trail` (names, from the root down) leads to, or null when the tree has none. */
export function folderAt(tree: DuDir, trail: string[]): DuDir | null {
  let at: DuDir = tree;
  for (const name of trail) {
    const next = at.children.find((c) => c.name === name);
    if (!next) return null;
    at = next;
  }
  return at;
}

/** The PS4 path of `trail` below `root`. */
export function trailPath(root: string, trail: string[]): string {
  const base = root === "/" ? "" : root.replace(/\/+$/, "");
  return trail.length ? `${base}/${trail.join("/")}` : root;
}

/** `part` as a share of `whole`, 0..100. */
export function share(part: number, whole: number): number {
  if (whole <= 0 || part <= 0) return 0;
  return Math.min(100, (part / whole) * 100);
}

/** Why a folder was not read, in words. */
export function noteKey(note: string | undefined): string | null {
  switch (note) {
    case "system":
      return "du_note_system";
    case "too_deep":
      return "du_note_too_deep";
    case "unreadable":
      return "du_note_unreadable";
    case "not_scanned":
      return "du_note_not_scanned";
    default:
      return note ? "du_note_unreadable" : null;
  }
}

/** Why a walk stopped early, in words. */
export function partialKey(partial: string | undefined): string | null {
  switch (partial) {
    case "cancelled":
      return "du_partial_cancelled";
    case "folder_limit":
      return "du_partial_folder_limit";
    case "time_limit":
      return "du_partial_time_limit";
    default:
      return null;
  }
}
