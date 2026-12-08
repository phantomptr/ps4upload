/**
 * Copy, move, permissions and text files in Files: the checks the dialogs make before calling
 * the engine. Pure (lib/fileOps.test.ts).
 */
import { normalize } from "./ps4Path";

/** Octal permission digits ("755", "0644"), at most 7777; the normalized text or null. */
export function parseMode(text: string): string | null {
  const t = text.trim();
  if (!/^[0-7]{3,4}$/.test(t)) return null;
  const n = parseInt(t, 8);
  return n <= 0o7777 ? n.toString(8).padStart(3, "0") : null;
}

/** What a mode means, by owner, group and others: "rwxr-xr-x". */
export function modeLetters(mode: string): string {
  const n = parseInt(mode, 8) & 0o777;
  let out = "";
  for (let shift = 6; shift >= 0; shift -= 3) {
    const b = (n >> shift) & 7;
    out += (b & 4 ? "r" : "-") + (b & 2 ? "w" : "-") + (b & 1 ? "x" : "-");
  }
  return out;
}

export type DestProblem = "not_absolute" | "same" | "inside";

/** Why `to` cannot take `from` (a copy or move to a new path), or null. */
export function destProblem(from: string, to: string): DestProblem | null {
  if (!to.trim().startsWith("/")) return "not_absolute";
  const a = normalize(from);
  const b = normalize(to.trim());
  if (a === b) return "same";
  if (b.startsWith(`${a}/`)) return "inside";
  return null;
}

/** A text file the app writes: at most `max` bytes as UTF-8. */
export function textFits(text: string, max: number): boolean {
  return new TextEncoder().encode(text).length <= max;
}
