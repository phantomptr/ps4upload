/** The Remote Play mini player's place: which corner of the window it sits in, and what a press on
 *  it was. The window itself is layout/RemotePlayMini.tsx. */
import { safeGetItem, safeSetItem } from "./safeStorage";

/** Top or bottom, left or right (of the window, whichever way the language is read). */
export type MiniCorner = "tl" | "tr" | "bl" | "br";

const CORNER_KEY = "ps4upload.rp.mini_corner.v1";
const CORNERS: readonly MiniCorner[] = ["tl", "tr", "bl", "br"];

export function loadCorner(): MiniCorner {
  const v = safeGetItem(CORNER_KEY) as MiniCorner;
  return CORNERS.includes(v) ? v : "br";
}

export function saveCorner(c: MiniCorner): void {
  safeSetItem(CORNER_KEY, c);
}

/** The corner nearest to where it was dropped (its middle, in a window of that size). */
export function nearestCorner(x: number, y: number, width: number, height: number): MiniCorner {
  return `${y < height / 2 ? "t" : "b"}${x < width / 2 ? "l" : "r"}`;
}

/** A press that moved less than this is a tap (back to Play), not a drag. */
export const DRAG_SLOP_PX = 6;
