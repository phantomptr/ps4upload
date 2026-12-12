/**
 * "Space no file uses" in Clean up: which drives the check is for, and what its numbers say.
 * Pure; lib/heldSpace.test.ts covers it.
 *
 * The check reads a drive's used space (total - free), adds up its files with the disk usage walk,
 * and reads the used space again. The walk sees each file's size, not the blocks it takes, so each
 * file and folder is allowed up to SLACK_PER_ENTRY on top before any space is called lost.
 */
import type { DriveRow } from "./drives";

const MIB = 1024 ** 2;
/** Space below this that no file explains is the file system's own bookkeeping. */
export const HELD_MIN = 1024 ** 3;
/** What one file or folder may take beyond its size (a drive's blocks are at most this big). */
export const SLACK_PER_ENTRY = MIB;
/** How much the used space may move during the count before it is not a fair comparison. */
export const SETTLE_SLACK = 64 * MIB;

export type HeldVerdict = "clear" | "held" | "partial" | "busy";

/** USB and extended storage drives. Not the internal drive (the PS4 keeps folders there the
 *  helper cannot read), and not a drive formatted with space kept back for the system (UFS),
 *  which would read as used. */
export function checkableDrives(rows: readonly DriveRow[]): DriveRow[] {
  return rows.filter((r) => (r.kind === "usb" || r.kind === "extended") && r.total > 0 && !/ufs/i.test(r.fs));
}

export interface HeldCount {
  /** total - free before and after the count. */
  usedBefore: number;
  usedAfter: number;
  /** What the files on the drive add up to. */
  filesBytes: number;
  files: number;
  dirs: number;
  /** Folders not read. */
  skipped: number;
  /** The walk stopped early. */
  partial: boolean;
}

/** Space used that no file holds (never below 0), and what to say about it. */
export function assessHeld(c: HeldCount): { unaccounted: number; verdict: HeldVerdict } {
  const unaccounted = Math.max(0, c.usedAfter - c.filesBytes);
  if (Math.abs(c.usedBefore - c.usedAfter) > SETTLE_SLACK) return { unaccounted, verdict: "busy" };
  const allowed = HELD_MIN + (c.files + c.dirs) * SLACK_PER_ENTRY;
  if (unaccounted < allowed) return { unaccounted, verdict: "clear" };
  if (c.skipped > 0 || c.partial) return { unaccounted, verdict: "partial" };
  return { unaccounted, verdict: "held" };
}

/** The i18n key of a verdict's line: a count that read every folder it reached but had to stop
 *  early says so in its own words. */
export function heldLineKey(v: HeldVerdict, skipped = 0): string {
  if (v === "partial" && skipped === 0) return "cleanup_held_partial_limit";
  return `cleanup_held_${v === "held" ? "found" : v}`;
}
