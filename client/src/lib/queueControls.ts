/** The queue's whole-list presses on Upload & Install (Start, Stop, Retry failed, Clear all): which
 *  of one PS4's queue items and uploads each is about. Pure. */
import type { QueueItem, Transfer } from "../api/engine";
import { GAME_NOT_INSTALLED } from "./install";

export interface QueuePlan {
  /** What "Stop queue" pauses: everything waiting, and an upload that runs. A running install
   *  goes on whatever the queue says. */
  pauseItems: string[];
  pauseTransfers: string[];
  /** What "Start queue" resumes: only what is paused. */
  resumeItems: string[];
  resumeTransfers: string[];
  /** What "Retry failed uploads" sends again. */
  retryItems: string[];
  retryTransfers: string[];
  /** What "Clear all" takes off: everything but a running install. */
  removeItems: string[];
  cancelTransfers: string[];
  counts: { running: number; waiting: number; failed: number; done: number };
}

export function queuePlan(queue: readonly QueueItem[], transfers: readonly Transfer[], addr: string): QueuePlan {
  const items = queue.filter((i) => i.addr === addr);
  // An upload the queue runs is a transfer too: the queue item is the one to press and to count.
  const jobs = new Set(items.map((i) => i.job).filter(Boolean));
  const own = transfers.filter((t) => t.addr === addr && !jobs.has(t.id));
  const ids = <T extends { id: string }>(list: readonly T[], when: (x: T) => boolean) => list.filter(when).map((x) => x.id);
  const isUpload = (i: QueueItem) => i.kind === "upload" || i.kind === "archive";
  const failed = (i: QueueItem) => i.status === "failed" || i.status === "interrupted";
  const count = (a: (i: QueueItem) => boolean, b: (t: Transfer) => boolean) => items.filter(a).length + own.filter(b).length;
  return {
    pauseItems: ids(items, (i) => i.status === "queued" || (i.status === "running" && isUpload(i))),
    pauseTransfers: ids(own, (t) => t.state === "queued" || t.state === "running"),
    // One that waits for its game goes on once the game is there: starting it now would only fail.
    resumeItems: ids(items, (i) => i.status === "paused" && i.code !== GAME_NOT_INSTALLED),
    resumeTransfers: ids(own, (t) => t.state === "paused"),
    retryItems: ids(items, (i) => failed(i) && isUpload(i)),
    retryTransfers: ids(own, (t) => t.state === "failed"),
    removeItems: ids(items, (i) => i.status !== "running" || isUpload(i)),
    cancelTransfers: ids(own, (t) => t.state === "queued" || t.state === "running" || t.state === "paused"),
    counts: {
      running: count(
        (i) => i.status === "running",
        (t) => t.state === "running",
      ),
      waiting: count(
        (i) => i.status === "queued" || i.status === "paused",
        (t) => t.state === "queued" || t.state === "paused",
      ),
      failed: count(failed, (t) => t.state === "failed"),
      done: count(
        (i) => i.status === "done",
        (t) => t.state === "done",
      ),
    },
  };
}

/** Where a waiting item can go in its PS4's line: the positions one up and one down, or null. */
export function moves(queue: readonly QueueItem[], id: string): { up: number | null; down: number | null } {
  const item = queue.find((i) => i.id === id);
  if (!item || (item.status !== "queued" && item.status !== "paused")) return { up: null, down: null };
  const at = item.position;
  if (at === undefined) return { up: null, down: null };
  const last = Math.max(
    ...queue
      .filter((i) => i.console === item.console && (i.status === "queued" || i.status === "paused"))
      .map((i) => i.position ?? 0),
  );
  return { up: at > 0 ? at - 1 : null, down: at < last ? at + 1 : null };
}
