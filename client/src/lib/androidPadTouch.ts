// A PlayStation controller's touchpad on Android, where it is a pointing device of its own and not
// part of the controller: while a stream plays the app reads it itself and hands it over here
// (MainActivity, step 12 of scripts/release/android-postinit-patch.sh), so it is the controller's
// touchpad in the game instead of a cursor on the page.

/** The PS4 touchpad's space. */
const TOUCH_W = 1920;
const TOUCH_H = 942;

interface Finger {
  id: number;
  /** 0 to 1, across and down the pad. */
  x: number;
  y: number;
}

/** What the app sends: the press of the pad, or the fingers on it. */
interface PadTouchMessage {
  click?: boolean;
  fingers?: Finger[];
}

declare global {
  interface Window {
    __ps4uPadTouch?: (m: PadTouchMessage) => void;
  }
}

export interface PadTouch {
  /** The finger in the PS4's touchpad space (x 0-1919, y 0-941), or none. */
  touch: [number, number] | null;
  click: boolean;
}

let now: PadTouch = { touch: null, click: false };
let following: number | null = null;
let changed: (() => void) | null = null;

/** Called on every change, so a quick tap is sent at once. */
export function onPadTouch(fn: () => void): void {
  changed = fn;
}

export function padTouch(): PadTouch {
  return now;
}

/** Follows the first finger until it lifts, so a second one never makes the point jump. */
export function applyPadTouch(m: PadTouchMessage): void {
  if (typeof m?.click === "boolean") now = { ...now, click: m.click };
  if (!Array.isArray(m?.fingers)) return changed?.();
  const f = m.fingers.find((g) => g.id === following) ?? m.fingers[0];
  following = f ? f.id : null;
  const at = (v: number, n: number) => Math.max(0, Math.min(n - 1, Math.round(v * (n - 1))));
  now = { ...now, touch: f ? [at(f.x, TOUCH_W), at(f.y, TOUCH_H)] : null };
  changed?.();
}

export function installPadTouch(): void {
  if (typeof window !== "undefined") window.__ps4uPadTouch = applyPadTouch;
}
