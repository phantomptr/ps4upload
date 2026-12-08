/**
 * Uploading an archive (.zip, .7z, .rar) that the engine extracts into a PS4 folder on the way.
 * The pure parts of the Files screen's flow; lib/archive.test.ts covers them.
 */
import type { ArchiveCheck } from "../api/engine";

/** The archive kinds the engine reads (lower case, no dot). */
export const ARCHIVE_EXTENSIONS: readonly string[] = ["zip", "7z", "rar"];

/** A .zip, .7z or .rar by its name (a multi-part .rar's parts all end in .rar). */
export function isArchivePath(path: string): boolean {
  const m = /\.([^./\\]+)$/.exec(path.trim());
  return !!m && ARCHIVE_EXTENSIONS.includes(m[1].toLowerCase());
}

/** The engine wants a .rar's password (none was given, or it was wrong). */
export function needsPassword(reason: string | undefined): boolean {
  return reason === "archive_password_required" || reason === "archive_password_wrong";
}

/** What the confirm step says about room on the PS4: it fits, it does not (no start), or the
 *  free space could not be read (the upload may still start; the engine checks again). */
export type Room = "fits" | "no_room" | "unknown";

export function roomFor(check: Pick<ArchiveCheck, "fits" | "freeBytes">): Room {
  if (check.fits === false) return "no_room";
  if (check.fits === true && check.freeBytes !== null) return "fits";
  return "unknown";
}
