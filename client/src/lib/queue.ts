/**
 * The engine's queue on the Transfers screen: which items show and which presses each offers.
 * Pure; lib/queue.test.ts covers it.
 */
import type { QueueItem, QueueList } from "../api/engine";

/** How often the queue is read while something runs in it or is about to. */
export const QUEUE_POLL_MS = 2000;
/** And while nothing does: it is empty, all of it is over or paused, or every PS4 with something
 *  waiting is one that does not answer. */
export const QUEUE_IDLE_MS = 15_000;

export function queuePace({ items, consoles }: QueueList): number {
  const away = new Set(consoles.filter((c) => c.state === "waiting" && c.waitingFor === "console").map((c) => c.console));
  const soon = items.some((i) => i.status === "running" || (i.status === "queued" && !away.has(i.console)));
  return soon ? QUEUE_POLL_MS : QUEUE_IDLE_MS;
}

/** The engine's uploads and archives the queue runs now whose transfer no Activity entry follows
 *  yet: each gets one, so it ends with a message (and a system notification) like an upload
 *  started here. */
export function uploadsToFollow(items: QueueItem[], followed: (transferId: string) => boolean): QueueItem[] {
  return items.filter(
    (i) => (i.kind === "upload" || i.kind === "archive") && i.status === "running" && !!i.job && !followed(i.job),
  );
}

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
