/**
 * Bringing a PS4 up by itself (Settings › This PS4): when the app may send something nobody
 * pressed for. Pure; state/bringUp.ts watches and sends.
 *
 * The app never connects to a payload loader but to send (an empty connection can upset it), so it
 * cannot see one start. It tries instead: a loader that is not there refuses at once and nothing
 * happens on the PS4; one that is there gets the helper.
 */
import type { ConsoleLight } from "../state/consoleStatus";

/** After a PS4 is first seen without its helper: its own start-up has this long to finish. */
export const SETTLE_MS = 90_000;
/** Between two tries, and after FEW_TRIES of them. */
export const TRY_MS = 60_000;
export const TRY_LATER_MS = 5 * 60_000;
export const FEW_TRIES = 15;

/** What is known of one PS4. */
export interface Watch {
  /** "new": its helper was not seen since the app opened. "lost": it was, and then stopped with
   *  the PS4 still on. "away": it was, and then the PS4 itself went (off, in rest mode, or off the
   *  network). */
  phase: "new" | "lost" | "away";
  /** Since when it is on without its helper (ms); null: it is not. */
  since: number | null;
  tries: number;
  lastTry: number;
  /** Something was delivered since then: never a second time. */
  delivered: boolean;
  /** The person stopped the helper here: it stays off until the PS4 was away. */
  heldOff: boolean;
}

export const FRESH: Watch = { phase: "new", since: null, tries: 0, lastTry: 0, delivered: false, heldOff: false };

/** A PS4's new light. */
export function onLight(w: Watch, light: ConsoleLight, now: number): Watch {
  switch (light) {
    case "up":
    case "pairing":
      return { ...FRESH, phase: "lost" };
    case "idle":
      return w.since === null ? { ...w, since: now } : w;
    case "down":
      return { ...FRESH, phase: w.phase === "new" ? "new" : "away" };
    default:
      return w;
  }
}

export type AutoAction = "bring-up" | "helper";

/** What to do for a PS4 now, if anything. */
export function autoAction(
  w: Watch,
  set: { autoBringUp: boolean; reconnect: boolean },
  now: number,
): AutoAction | null {
  if (w.since === null || w.delivered || w.heldOff || now - w.since < SETTLE_MS) return null;
  const action: AutoAction | null =
    w.phase !== "lost" && set.autoBringUp ? "bring-up" : w.phase !== "new" && set.reconnect ? "helper" : null;
  if (!action) return null;
  return w.tries > 0 && now - w.lastTry < (w.tries < FEW_TRIES ? TRY_MS : TRY_LATER_MS) ? null : action;
}
