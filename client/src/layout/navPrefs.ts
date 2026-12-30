/**
 * The sidebar as the person arranged it: Home, Play and Rooms first, then the pinned screens in
 * pin order, Bug Report and Thanks, then the sections, each without the pinned and hidden screens.
 * The fixed screens and Settings are never hidden or moved (navItems FIXED_NAV).
 */
import { ALL_NAV_ITEMS, groupNavItems, isArrangeable, NAV_ITEMS, TOP_NAV_ITEMS, type NavGroup, type NavItem } from "./navItems";

export { isArrangeable };

export interface ArrangedNav {
  /** Home, then Play and Rooms where they are neither pinned nor hidden. */
  top: NavItem[];
  pinned: NavItem[];
  groups: NavGroup[];
}

/**
 * The sections as shown. Grouped before the hidden and pinned screens are taken out: a section's
 * name rides on its first screen, so taking that one out first would fold the rest into the
 * section above. A section with nothing left goes.
 */
export function arrangeNav(
  hidden: readonly string[],
  pinned: readonly string[],
): ArrangedNav {
  const byRoute = new Map(ALL_NAV_ITEMS.map((i) => [i.to, i]));
  const pins = pinned
    .filter((to) => isArrangeable(to) && !hidden.includes(to))
    .map((to) => byRoute.get(to))
    .filter((i): i is NavItem => !!i);
  const shown = (i: NavItem) => !pins.includes(i) && (!isArrangeable(i.to) || !hidden.includes(i.to));
  const groups = groupNavItems(NAV_ITEMS)
    .map((g) => ({ section: g.section, items: g.items.filter(shown) }))
    .filter((g) => g.items.length > 0);
  return { top: TOP_NAV_ITEMS.filter(shown), pinned: pins, groups };
}

/** Pins or unpins a screen. Any number of them can be pinned. */
export function togglePin(pinned: readonly string[], to: string): string[] {
  if (!isArrangeable(to)) return [...pinned];
  return pinned.includes(to) ? pinned.filter((p) => p !== to) : [...pinned, to];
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

/** Moves a pinned screen one place up (-1) or down (1) among the ones shown: a pin that does not
 *  show (a hidden screen's) is stepped over, and keeps its place. */
export function movePin(hidden: readonly string[], pinned: readonly string[], to: string, delta: -1 | 1): string[] {
  const shown = arrangeNav(hidden, pinned).pinned.map((i) => i.to);
  const other = shown[shown.indexOf(to) + delta];
  if (!shown.includes(to) || other === undefined) return [...pinned];
  return pinned.map((p) => (p === to ? other : p === other ? to : p));
}
