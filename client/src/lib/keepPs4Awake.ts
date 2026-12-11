/** Which PS4s the app keeps out of rest mode now: the pure part of state/keepPs4Awake.ts. */
import type { QueueItem } from "../api/engine";
import type { ConsoleRuntime } from "../state/consoleStatus";
import type { ActivityEntry } from "./activity";
import { stillBusy } from "./restAfterJobs";

/**
 *  "off":       never; the PS4 rests on its own schedule.
 *  "transfers": while an upload, install or copy runs on it (default).
 *  "always":    as long as the app is open and its helper answers.
 *
 * Putting the PS4 to rest by hand works in all three.
 */
export type KeepPs4Awake = "off" | "transfers" | "always";

export const KEEP_PS4_AWAKE: readonly KeepPs4Awake[] = ["off", "transfers", "always"];

/** Each by its own choice (`modeOf`). Only a PS4 whose helper answers is asked: keeping one awake is not waking it. */
export function keepPs4AwakeTargets(
  modeOf: (addr: string) => KeepPs4Awake,
  addrs: readonly string[],
  byAddr: Record<string, Pick<ConsoleRuntime, "light"> | undefined>,
  entries: readonly ActivityEntry[],
  queue: readonly Pick<QueueItem, "addr" | "console" | "status">[],
): string[] {
  return addrs.filter((a) => {
    const mode = modeOf(a);
    return mode !== "off" && byAddr[a]?.light === "up" && (mode === "always" || stillBusy(a, entries, queue));
  });
}
