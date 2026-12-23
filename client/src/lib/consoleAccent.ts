// The colour of a PS4's badge (layout/ConsoleAvatar). It goes with the PS4, not with its place in
// the list: moving one up or down must not swap the colours people know them by. No two have the
// same one while there are colours left, and every device with the same list gives the same ones.

import { hostOf } from "./addr";

/** Mid-tones that read on every theme (mixed with the theme's own text and base in index.css). */
export const CONSOLE_ACCENTS = [
  "#3b82f6", // blue
  "#a855f7", // violet
  "#f59e0b", // amber
  "#10b981", // emerald
  "#ec4899", // pink
  "#06b6d4", // cyan
  "#ef4444", // red
  "#84cc16", // lime
] as const;

/** Where a PS4 starts looking for its colour: its address's last number, so neighbours differ. */
function seed(host: string): number {
  const last = /\.(\d{1,3})$/.exec(host);
  if (last) return Number(last[1]);
  let h = 0;
  for (const ch of host) h = (h * 31 + ch.codePointAt(0)!) >>> 0;
  return h;
}

/** Each saved PS4's colour, by its address without a port. */
export function consoleAccents(addrs: readonly string[]): Record<string, string> {
  const n = CONSOLE_ACCENTS.length;
  const hosts = [...new Set(addrs.map(hostOf))].sort();
  const taken = new Set<number>();
  const out: Record<string, string> = {};
  for (const host of hosts) {
    if (taken.size === n) taken.clear();
    let i = seed(host) % n;
    while (taken.has(i)) i = (i + 1) % n;
    taken.add(i);
    out[host] = CONSOLE_ACCENTS[i];
  }
  return out;
}
