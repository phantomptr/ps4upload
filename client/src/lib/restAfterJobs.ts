/**
 * "Put the PS4 in rest mode after uploads and installs finish" (Settings › This PS4): the pure
 * part. state/restAfterJobs.ts listens for finished jobs and asks this whether to rest a PS4.
 */
import type { ActivityEntry, ActivityKind } from "./activity";
import type { InstallItem } from "./install";

/** A job of these kinds that finishes well can put the PS4 to rest. */
const TRIGGERS: ReadonlySet<ActivityKind> = new Set(["upload", "install", "install_file"]);

/** While one of these runs on the PS4, it stays awake. */
const KEEPS_AWAKE: ReadonlySet<ActivityKind> = new Set([
  "upload",
  "download",
  "install",
  "install_file",
  "save_backup",
  "save_restore",
  "uninstall",
  "delete",
]);

/** How long to wait after the last job before resting: the next queued install starts in this
 *  time, and the person can still turn the setting off. */
export const REST_DELAY_MS = 30_000;

/** The PS4 a finished entry should put to rest, or null. */
export function restTrigger(entry: ActivityEntry, enabled: boolean, fallbackAddr: string | null): string | null {
  if (!enabled || entry.outcome !== "done" || !TRIGGERS.has(entry.kind)) return null;
  return entry.addr || fallbackAddr || null;
}

/** Whether anything still runs or waits on this PS4: then it is not rested. */
export function stillBusy(addr: string, entries: readonly ActivityEntry[], installs: readonly InstallItem[]): boolean {
  if (entries.some((e) => e.outcome === "running" && KEEPS_AWAKE.has(e.kind) && (!e.addr || e.addr === addr))) {
    return true;
  }
  return installs.some(
    (i) => i.addr === addr && (i.state === "waiting" || i.state === "uninstalling" || i.state === "starting" || i.state === "installing"),
  );
}
