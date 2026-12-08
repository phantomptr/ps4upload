/**
 * The upload controls' pure parts: the speed-limit field, and which presses a transfer offers.
 * lib/transferControls.test.ts covers them.
 */
import type { Transfer } from "../api/engine";

/** The highest limit the engine takes, in MB/s. */
export const MAX_LIMIT_MBPS = 100000;

/** The text in the field as a limit: a number above 0, null for none (empty or 0), or undefined
 *  when it is not one. */
export function parseLimit(text: string): number | null | undefined {
  const t = text.trim().replace(",", ".");
  if (t === "") return null;
  const n = Number(t);
  if (!Number.isFinite(n) || n < 0 || n > MAX_LIMIT_MBPS) return undefined;
  return n === 0 ? null : n;
}

export type TransferPress = "pause" | "resume" | "send_now" | "cancel" | "retry";

/** The presses a transfer offers, in the order they are shown. "Send now" only when another
 *  upload to the same PS4 waits or runs ahead of it. */
export function pressesFor(t: Transfer, all: Transfer[]): TransferPress[] {
  const others = all.some(
    (o) => o.id !== t.id && o.addr === t.addr && (o.state === "running" || o.state === "queued"),
  );
  switch (t.state) {
    case "running":
      return ["pause", "cancel"];
    case "queued":
      return others && !t.sendNow ? ["send_now", "pause", "cancel"] : ["pause", "cancel"];
    case "paused":
      return others ? ["resume", "send_now", "cancel"] : ["resume", "cancel"];
    case "failed":
    case "cancelled":
      return ["retry"];
    case "done":
      return [];
  }
}
