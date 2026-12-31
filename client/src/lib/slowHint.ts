/**
 * What a running upload says about its speed (Transfers): what holds it back, whether that is
 * worth a hint, and how its time left splits between sending and the PS4 writing.
 * lib/slowHint.test.ts covers it.
 */
import type { Bottleneck, Transfer } from "../api/engine";

const MIB = 1024 * 1024;

/** How long an upload must look slow before the hint shows: it must never nag. */
export const HINT_AFTER_MS = 30_000;
/** What even a 100 Mb/s link carries, bytes/s. */
export const LINK_100_BPS = (100 * 1000 * 1000) / 8;

export type SlowCause = Exclude<Bottleneck, "memory"> | "cap" | "hundred";

/** What a full 100 Mb/s link settles at, bytes/s: about 11 to 11.8 MB/s, a little less with small
 *  files between. */
const HUNDRED_MIN_BPS = 9_500_000;
const HUNDRED_MAX_BPS = 12_200_000;

/**
 * Why a running upload is slow, once it has been so for half a minute, or null. A speed limit
 * the person set is a cause of its own (running at it); otherwise the transfer must name what
 * holds it back (the network, the files on this computer, the PS4's drive or its file-creating
 * workers) and run below what a 100 Mb/s link carries. "memory" (the PS4's full receive window)
 * says too little on its own: a slow link fills it too. The network at just the speed of a full
 * 100 Mb/s link is that: one bad wire in a cable is enough for it.
 */
export function slowCause(input: {
  bytesPerSec: number;
  bottleneck: Bottleneck | undefined;
  sustainedMs: number;
  capMbps: number | null;
}): SlowCause | null {
  if (!(input.bytesPerSec > 0) || input.sustainedMs < HINT_AFTER_MS) return null;
  if (input.capMbps && input.capMbps > 0) {
    const cap = input.capMbps * MIB;
    return input.bytesPerSec >= cap * 0.7 && input.bytesPerSec <= cap * 1.3 ? "cap" : null;
  }
  if (!input.bottleneck || input.bottleneck === "memory") return null;
  if (input.bottleneck === "network" && input.bytesPerSec >= HUNDRED_MIN_BPS && input.bytesPerSec <= HUNDRED_MAX_BPS) {
    return "hundred";
  }
  return input.bytesPerSec < LINK_100_BPS ? input.bottleneck : null;
}

/** An SSD or a good NAS reads faster than this; below it, reading is worth naming as the reason. */
const SLOW_READ_BPS = 50_000_000;

/** How the PS4 fetched a package from this computer in the last half minute, as the engine measured
 *  it: only of an even flow. `reading`: reading it here took the time. */
export interface Lately {
  bytesPerSec: number;
  reading: boolean;
}

/** Why a running install is slow, where that is certain: reading the package here takes the time, or
 *  it runs at just what a 100 Mbit link carries. A PS4 that takes the data slowly is not explained:
 *  its drive and the network look the same from here. */
export function slowInstallKey(lately: Lately | null): "install_slow_source" | "install_slow_hundred" | null {
  if (!lately) return null;
  if (lately.reading) return lately.bytesPerSec < SLOW_READ_BPS ? "install_slow_source" : null;
  return lately.bytesPerSec >= HUNDRED_MIN_BPS && lately.bytesPerSec <= HUNDRED_MAX_BPS ? "install_slow_hundred" : null;
}

/** A running upload's time left, in seconds: sending what is left, the PS4 writing what it has
 *  received after that, and both together. Null until there is a pace to go by. */
export function etaParts(t: Pick<Transfer, "bytesTotal" | "bytesDone" | "bytesSent" | "speedBps" | "writtenBps">): {
  transfer: number;
  commit: number;
  total: number;
} | null {
  const total = t.bytesTotal;
  const sent = Math.max(t.bytesSent ?? 0, t.bytesDone);
  if (!(total > 0) || !(t.speedBps > 0)) return null;
  const transfer = Math.max(0, total - sent) / t.speedBps;
  const written = t.writtenBps ?? 0;
  // Without a writing pace yet, the PS4 is taken to keep up.
  const allWritten = written > 0 ? Math.max(0, total - t.bytesDone) / written : transfer;
  const all = Math.max(transfer, allWritten);
  return { transfer: Math.round(transfer), commit: Math.round(all - transfer), total: Math.round(all) };
}
