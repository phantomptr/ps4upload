/**
 * The engine's queue on the Transfers screen: which items show and which presses each offers.
 * Pure; lib/queue.test.ts covers it.
 */
import type { QueueItem } from "../api/engine";

export interface QueueRow {
  item: QueueItem;
  /** The first waiting item of its PS4: the one a wait reason is about. */
  first: boolean;
  canMoveUp: boolean;
  canPause: boolean;
  canResume: boolean;
  canRemove: boolean;
}

/** What is not over, and what ended badly and waits for someone (failed, interrupted): running
 *  first, then waiting in line order, then the ones to look at. Done and cancelled items are left
 *  to Transfers and Install. */
export function queueRows(items: QueueItem[]): QueueRow[] {
  const shown = items.filter((i) => i.status !== "done" && i.status !== "cancelled");
  const rank = (i: QueueItem) =>
    i.status === "running" ? 0 : i.status === "queued" || i.status === "paused" ? 1 : 2;
  const ordered = shown
    .map((item, at) => ({ item, at }))
    .sort((a, b) => rank(a.item) - rank(b.item) || a.at - b.at)
    .map((x) => x.item);
  const firstSeen = new Set<string>();
  return ordered.map((item) => {
    const queued = item.status === "queued";
    const first = queued && !firstSeen.has(item.console);
    if (queued) firstSeen.add(item.console);
    const waiting = item.status === "queued" || item.status === "paused";
    return {
      item,
      first,
      canMoveUp: waiting && (item.position ?? 0) > 0,
      // A running install goes on whatever the queue says.
      canPause: item.status === "queued" || (item.status === "running" && item.kind === "upload"),
      canResume: item.status === "paused" || item.status === "failed" || item.status === "interrupted",
      canRemove: item.status !== "running",
    };
  });
}
