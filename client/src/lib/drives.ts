/**
 * The PS4's drives as Home and Hardware show them, one row per mounted partition: internal
 * storage, each USB drive and extended storage, with how full each one is. Pure
 * (lib/drives.test.ts).
 */
import { storageSummary, type Volume } from "../api/engine";

export type DriveKind = "internal" | "usb" | "extended";

export interface DriveRow {
  path: string;
  kind: DriveKind;
  /** USB drive 1, 2...; extended storage 1, 2... (0 for internal). */
  n: number;
  free: number;
  total: number;
  /** Whole percent used, 0..100. */
  usedPct: number;
  /** The name the person gave it. */
  name?: string;
  /** The partition: its format as the PS4 names it ("exfatfs"), and its device ("da0s1"); ""
   *  when not known. */
  fs: string;
  device: string;
}

/** Below this much free space on the internal drive, games and updates may not fit. */
export const LOW_SPACE_BYTES = 10 * 1024 ** 3;

/** From this much used, a drive's bar is red, and Health says the internal drive is nearly full. */
export const NEARLY_FULL_PCT = 90;

/** The drive `path` is on: the longest of the listed ones it lies under, and the internal storage
 *  (listed as /user) for /data. Null when that is not known. */
export function driveOf(volumes: readonly Volume[], path: string): Volume | null {
  const under = (root: string) => path === root || path.startsWith(`${root.replace(/\/$/, "")}/`);
  const own = volumes.filter((v) => v.path !== "/" && v.total > 0 && under(v.path)).sort((a, b) => b.path.length - a.path.length)[0];
  return own ?? (under("/data") ? (volumes.find((v) => v.path === "/user" && v.total > 0) ?? null) : null);
}

function usedPct(v: Volume): number {
  if (!(v.total > 0)) return 0;
  const used = Math.max(0, v.total - v.free);
  return Math.max(0, Math.min(100, Math.round((used / v.total) * 100)));
}

export function driveRows(volumes: Volume[]): DriveRow[] {
  const { internal, usb } = storageSummary(volumes);
  const extended = volumes
    .filter((v) => /^\/mnt\/ext\d+$/.test(v.path))
    .sort((a, b) => a.path.localeCompare(b.path));
  const row = (v: Volume, kind: DriveKind, n: number): DriveRow => ({
    path: v.path,
    kind,
    n,
    free: v.free,
    total: v.total,
    usedPct: usedPct(v),
    ...(v.driveName ? { name: v.driveName } : {}),
    fs: v.fs,
    device: (v.device ?? "").replace(/^\/dev\//, ""),
  });
  return [
    ...(internal ? [row(internal, "internal", 0)] : []),
    ...usb.map((v) => row(v, "usb", Number(v.path.slice("/mnt/usb".length)) + 1)),
    ...extended.map((v) => row(v, "extended", Number(v.path.slice("/mnt/ext".length)) + 1)),
  ];
}

/** The internal drive has less than LOW_SPACE_BYTES free (false when it is not known). */
export function lowOnSpace(rows: DriveRow[]): boolean {
  const internal = rows.find((r) => r.kind === "internal");
  return !!internal && internal.total > 0 && internal.free < LOW_SPACE_BYTES;
}
