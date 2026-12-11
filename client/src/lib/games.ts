import { formatDate } from "./formatDate";

/** Up to two letters for a tile without an icon: "The Last Guardian" → "TL", "Spotify" → "SP". */
export function initials(name: string): string {
  const words = (name.match(/[\p{L}\p{N}]+/gu) ?? []).map((w) => Array.from(w));
  const [first, second] = words;
  if (!first) return "?";
  const letters = second ? [first[0], second[0]] : first.slice(0, 2);
  return letters.join("").toUpperCase();
}

/** "2026-01-15 08:12:34" (the PS4's local time) in the user's language; the text as it is when
 *  it isn't a date. */
export function formatInstalled(s: string, locale?: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?/.exec(s);
  if (!m) return s;
  const d = new Date(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +(m[6] ?? 0));
  if (Number.isNaN(d.getTime())) return s;
  return formatDate(d, "datetime", locale) || s;
}
