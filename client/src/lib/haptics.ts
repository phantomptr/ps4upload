import { isAndroid } from "./platform";
import { useAccessibility } from "../state/accessibility";

/** A short vibration for what was just touched:
 *
 *    tap       10 ms, a light tap on a button
 *    selection  8 ms, a switch or a choice changed
 *    confirm   20 ms, a dialog confirmed
 *    danger    a double buzz, a destructive confirm
 *
 *  Silent when there is no vibrator to use (iPhones and iPads give pages none; a computer has
 *  none) or Haptic feedback is off in Settings › Accessibility. A no-op, not an error, so callers
 *  call it without checking. */
export type HapticKind = "tap" | "confirm" | "danger" | "selection";

const PATTERNS: Record<HapticKind, number | number[]> = {
  tap: 10,
  confirm: 20,
  danger: [20, 50, 40],
  selection: 8,
};

/** Whether this device can vibrate for the app at all (the setting is shown only there). */
export function hapticsPossible(): boolean {
  return isAndroid() && typeof navigator !== "undefined" && typeof navigator.vibrate === "function";
}

export function haptic(kind: HapticKind): void {
  if (!hapticsPossible()) return;
  if (!useAccessibility.getState().haptics) return;
  try {
    navigator.vibrate(PATTERNS[kind]);
  } catch {
    // A WebView that refuses: nothing to feel.
  }
}
