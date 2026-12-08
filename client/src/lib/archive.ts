/**
 * Uploading an archive (.zip, .7z, .rar, a tar) that the engine extracts into a PS4 folder on the way.
 * The pure parts of the Files screen's flow; lib/archive.test.ts covers them.
 */
import type { ArchiveCheck } from "../api/engine";

/** The archive kinds the engine reads by their last extension (lower case, no dot). */
export const ARCHIVE_EXTENSIONS: readonly string[] = [
  "zip",
  "7z",
  "rar",
  "tar",
  "tgz",
  "txz",
  "tzst",
  "tbz2",
  "tbz",
];

/** Packed tars named by two extensions: `.tar` then one of these. A lone `.gz` (or .xz, .zst,
 *  .bz2) is not an archive to the engine. */
const TAR_PACKINGS: readonly string[] = ["gz", "xz", "zst", "bz2"];

/** A .zip, .7z, .rar or tar by its name (a multi-part .rar's parts all end in .rar). */
export function isArchivePath(path: string): boolean {
  const name = path.trim().toLowerCase();
  const m = /(?:\.([^./\\]+))?\.([^./\\]+)$/.exec(name);
  if (!m) return false;
  if (ARCHIVE_EXTENSIONS.includes(m[2])) return true;
  return m[1] === "tar" && TAR_PACKINGS.includes(m[2]);
}

/** What the archive dialog leaves out unless the user changes it: computer clutter and backups
 *  nobody wants on the PS4. Keep in sync with the engine's default list
 *  (engine/crates/ps4upload-ava1/src/archive/excludes.rs). */
export const DEFAULT_EXCLUDES: readonly string[] = [
  ".DS_Store",
  "._*",
  "Thumbs.db",
  "desktop.ini",
  "*.esbak",
  ".git/**",
];

/** The user's "Leave out" text as patterns: one per line or comma-separated, trimmed, empty ones
 *  dropped. */
export function parseExcludes(text: string): string[] {
  return text
    .split(/[\n,]/)
    .map((p) => p.trim())
    .filter((p) => p !== "");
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
