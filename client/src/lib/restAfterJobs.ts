/**
 * "Put the PS4 in rest mode after uploads and installs finish" (Settings › This PS4): the pure
 * part. state/restAfterJobs.ts listens for finished jobs and asks this whether to rest a PS4.
 */
import type { QueueItem, Transfer } from "../api/engine";
import type { ActivityEntry, ActivityKind } from "./activity";

/** A job of these kinds that finishes well can put the PS4 to rest. */
const TRIGGERS: ReadonlySet<ActivityKind> = new Set(["upload", "extract", "install", "install_file", "install_link"]);

/** While one of these runs on the PS4, it stays awake. */
const KEEPS_AWAKE: ReadonlySet<ActivityKind> = new Set([
  "upload",
  "extract",
  "download",
  "install",
  "install_file",
  "install_link",
  "save_backup",
  "save_restore",
  "uninstall",
  "delete",
  "copy_to_ps4",
  "copy",
  "move",
  "unzip",
]);

/** How long to wait after the last job before resting: the next queued install starts in this
 *  time, and the person can still turn the setting off. */
export const REST_DELAY_MS = 30_000;
/** Looks in a row that can't tell whether the PS4 is in use, before it is left alone (10 minutes). */
export const MAX_UNKNOWN = 20;

/** The PS4 a finished entry should put to rest, or null. */
export function restTrigger(entry: ActivityEntry, fallbackAddr: string | null): string | null {
  if (entry.outcome !== "done" || !TRIGGERS.has(entry.kind)) return null;
  return entry.addr || fallbackAddr || null;
}

const host = (a: string) => a.trim().toLowerCase().replace(/:\d+$/, "");

/** Whether anything still runs or waits on this PS4: then it is not rested. `queue` is the
 *  engine's queue (uploads, archives and installs, from every app using the engine): an item that
 *  waits its turn or runs there keeps the PS4 awake; a paused one waits for someone. */
export function stillBusy(
  addr: string,
  entries: readonly ActivityEntry[],
  queue: readonly Pick<QueueItem, "addr" | "console" | "status">[],
): boolean {
  if (entries.some((e) => e.outcome === "running" && KEEPS_AWAKE.has(e.kind) && (!e.addr || e.addr === addr || e.fromAddr === addr))) {
    return true;
  }
  return queue.some(
    (i) =>
      (host(i.addr) === host(addr) || i.console === host(addr)) && (i.status === "queued" || i.status === "running"),
  );
}

/** Whether one of the engine's transfers runs or waits for its turn on this PS4. */
export function transferring(addr: string, transfers: readonly Pick<Transfer, "addr" | "state">[]): boolean {
  return transfers.some((t) => host(t.addr) === host(addr) && (t.state === "queued" || t.state === "running"));
}
