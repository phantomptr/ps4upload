/** How often Games looks through its folders again while it is on show, in seconds (0: only when
 *  asked). Kept on this device. */
import { safeGetItem, safeSetItem } from "./safeStorage";

const KEY = "ps4upload.games.look_again.v1";
export const LOOK_AGAIN_CHOICES: readonly number[] = [60, 300, 900, 1800, 3600, 7200];
const USUAL = 300;

export function readLookAgain(): number {
  const raw = safeGetItem(KEY);
  if (raw === null) return USUAL;
  const n = Number(raw);
  return n === 0 || LOOK_AGAIN_CHOICES.includes(n) ? n : USUAL;
}

export function saveLookAgain(seconds: number): void {
  safeSetItem(KEY, String(seconds));
}
