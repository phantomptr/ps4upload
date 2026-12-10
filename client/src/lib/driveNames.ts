/**
 * Names the person gives the PS4's drives ("Games SSD", "Backup HDD"). The engine keeps them by
 * each drive's own id and puts `drive_name` on the drives it can tell apart, so a name stays with
 * its drive when /mnt/usb0 and /mnt/usb1 swap. Pure, but for `setDriveName`
 * (lib/driveNames.test.ts).
 */
import { request, type RequestOptions, type Volume } from "../api/engine";
import type { DriveRow } from "./drives";

/** The longest name, in characters. */
export const DRIVE_NAME_MAX = 40;

/** The drive that holds `path` (the mount point itself included), or null. */
export function driveOf(path: string, rows: readonly DriveRow[]): DriveRow | null {
  let best: DriveRow | null = null;
  for (const r of rows) {
    if (path !== r.path && !path.startsWith(`${r.path}/`)) continue;
    if (!best || r.path.length > best.path.length) best = r;
  }
  return best;
}

/** "Backup HDD (/mnt/usb0)" for the named drive holding `path`; null when it has no name. */
export function namedDrive(path: string, rows: readonly DriveRow[]): string | null {
  const d = driveOf(path, rows);
  return d?.name ? `${d.name} (${d.path})` : null;
}

/** A USB or extended drive the helper has no id for: naming it saves a small file on it. */
export function needsMarker(v: Volume): boolean {
  return !v.driveId && !!v.driveIdWhy && v.writable && /^\/mnt\/(usb|ext)\d+$/.test(v.path);
}

/** The drive can be named: the engine sent its id, or it can be marked. */
export function canName(v: Volume): boolean {
  return !!v.driveId || needsMarker(v);
}

/** Names a drive ("" takes the name away). A drive without an id is named by its mount point. */
export async function setDriveName(addr: string, v: Volume, name: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/drive-name", {
    method: "PUT",
    json: { addr, name: name.trim(), ...(v.driveId ? { drive_id: v.driveId } : { path: v.path }) },
    timeoutMs: 30000,
    ...opts,
  });
}
