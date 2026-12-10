/**
 * When each saved PS4's status is asked again, and what one failed check means (PS5Upload's
 * rules). A check that says nothing (the engine is still starting) is asked again within seconds,
 * and a failure is confirmed by quick checks before it counts: a PS4 not seen yet is "down" only
 * after CONFIRM_CHECKS failures in a row, one that was up only after UP_MISS_THRESHOLD spread over
 * several seconds. Settled PS4s are asked every STATUS_POLL_MS, and only while the window shows.
 */
import type { ConsoleLight, ConsoleRuntime } from "../state/consoleStatus";
import type { ConsoleStatus } from "../api/engine";

/** How often a settled PS4 is asked. */
export const STATUS_POLL_MS = 10_000;
/** Failed checks in a row before a PS4 not seen yet counts as down. */
export const CONFIRM_CHECKS = 3;
/** The pause before each confirming check of a PS4 not seen yet. */
export const CONFIRM_DELAYS_MS = [1_000, 2_000];
/** Failed checks in a row before a PS4 that was up counts as down. */
export const UP_MISS_THRESHOLD = 3;
/** The pauses between them: a busy helper gets several seconds to answer. */
export const UP_MISS_DELAYS_MS = [3_000, 5_000];
/** Failed checks in a row after which a PS4 that is not the one on show is asked less often. */
export const DOWN_SLOW_AFTER = 6;
export const DOWN_SLOW_POLL_MS = 30_000;
/** While the engine is still starting, ask again after this long. */
export const ENGINE_STARTING_RETRY_MS = 1_000;
/** A check the engine could not answer: the first pause, doubled each time up to STATUS_POLL_MS. */
export const BLIND_RETRY_MS = 2_000;
/** After a wake, a helper send, or the network coming back: asked this often for a while. */
export const WAKE_POLL_MS = 2_000;
export const WAKE_WINDOW_MS = 60_000;

/** What one check said: the helper answers (or wants pairing); it does not; or no verdict (the
 *  engine itself did not answer). */
export type CheckOutcome = "up" | "miss" | "blind";

export type CheckAnswer = { status: ConsoleStatus; light: ConsoleLight } | "unreachable" | "blind";

/** A PS4's light after one check. `misses`: failures in a row before this one. */
export function applyCheck(
  prev: ConsoleRuntime,
  misses: number,
  answer: CheckAnswer,
  now: number,
): { runtime: ConsoleRuntime; misses: number; outcome: CheckOutcome } {
  if (answer === "blind") return { runtime: prev, misses, outcome: "blind" };
  if (answer !== "unreachable" && (answer.light === "up" || answer.light === "pairing")) {
    return { runtime: { light: answer.light, status: answer.status, at: now }, misses: 0, outcome: "up" };
  }
  const n = misses + 1;
  const wasUp = prev.light === "up" || prev.light === "pairing";
  if (wasUp && n < UP_MISS_THRESHOLD) return { runtime: prev, misses: n, outcome: "miss" };
  if (answer !== "unreachable") {
    // The PS4 itself says its helper does not run: nothing left to confirm.
    return { runtime: { light: "idle", status: answer.status, at: now }, misses: n, outcome: "miss" };
  }
  if (prev.light === "unknown" && n < CONFIRM_CHECKS) return { runtime: prev, misses: n, outcome: "miss" };
  return { runtime: { light: "down", status: prev.status, at: prev.at }, misses: n, outcome: "miss" };
}

/** How long to wait before asking a PS4 again. */
export function nextCheckDelay(s: {
  outcome: CheckOutcome;
  /** Its light after this check. */
  light: ConsoleLight;
  /** Failures in a row (for `miss`), or checks without a verdict in a row (for `blind`). */
  streak: number;
  /** The engine has not answered once yet since the app opened. */
  engineStarting?: boolean;
  /** Quick checks were asked for until this time. */
  wakeUntil?: number;
  /** The PS4 on show: always asked at the normal pace. */
  selected?: boolean;
  now: number;
}): number {
  let delay = STATUS_POLL_MS;
  if (s.outcome === "blind") {
    delay = s.engineStarting ? ENGINE_STARTING_RETRY_MS : Math.min(BLIND_RETRY_MS * 2 ** Math.max(0, s.streak - 1), STATUS_POLL_MS);
  } else if (s.outcome === "miss") {
    if (s.light === "unknown") delay = CONFIRM_DELAYS_MS[s.streak - 1] ?? STATUS_POLL_MS;
    else if (s.light === "up" || s.light === "pairing") delay = UP_MISS_DELAYS_MS[s.streak - 1] ?? STATUS_POLL_MS;
    else if (s.light === "down" && !s.selected && s.streak >= DOWN_SLOW_AFTER) delay = DOWN_SLOW_POLL_MS;
  }
  const waking = s.wakeUntil !== undefined && s.now < s.wakeUntil && s.light !== "up";
  return waking ? Math.min(delay, WAKE_POLL_MS) : delay;
}
