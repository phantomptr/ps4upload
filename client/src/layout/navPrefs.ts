/**
 * The sidebar as the person arranged it in Settings: Home first, then the pinned screens in pin
 * order, then the rest in their usual order; hidden screens left out. Home and Settings are never
 * hidden or moved (state/settings.ts FIXED_NAV).
 */
import { FIXED_NAV } from "../state/settings";
import type { NavItem } from "./navItems";

/** How many screens can be pinned: past this the sidebar's top is all pins. */
export const MAX_PINNED = 6;

/** Whether a screen can be pinned or hidden. */
export function isArrangeable(to: string): boolean {
  return !FIXED_NAV.includes(to);
}

export function arrangeNav(items: readonly NavItem[], hidden: readonly string[], pinned: readonly string[]): NavItem[] {
  const byRoute = new Map(items.map((i) => [i.to, i]));
  const home = items.filter((i) => i.to === "/home");
  const pins = pinned
    .filter((to) => isArrangeable(to) && !hidden.includes(to))
    .map((to) => byRoute.get(to))
    .filter((i): i is NavItem => !!i);
  const rest = items.filter(
    (i) => i.to !== "/home" && !pins.includes(i) && (!isArrangeable(i.to) || !hidden.includes(i.to)),
  );
  return [...home, ...pins, ...rest];
}

/** Pins or unpins a screen; a pin past MAX_PINNED is refused (the list comes back unchanged). */
export function togglePin(pinned: readonly string[], to: string): string[] {
  if (!isArrangeable(to)) return [...pinned];
  if (pinned.includes(to)) return pinned.filter((p) => p !== to);
  return pinned.length >= MAX_PINNED ? [...pinned] : [...pinned, to];
}

/** Hides or shows a screen; a hidden screen is unpinned too. */
export function toggleHidden(
  hidden: readonly string[],
  pinned: readonly string[],
  to: string,
): { hidden: string[]; pinned: string[] } {
  if (!isArrangeable(to)) return { hidden: [...hidden], pinned: [...pinned] };
  if (hidden.includes(to)) return { hidden: hidden.filter((h) => h !== to), pinned: [...pinned] };
  return { hidden: [...hidden, to], pinned: pinned.filter((p) => p !== to) };
}
