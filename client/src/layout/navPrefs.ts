/**
 * The sidebar as the person arranged it in Settings: the fixed screens (Home, Remote Play, Bug
 * Report) first, then the pinned screens in pin order, then the sections without the pinned and
 * hidden screens. The fixed screens and Settings are never hidden or moved (navItems FIXED_NAV).
 */
import { groupNavItems, isArrangeable, NAV_ITEMS, type NavGroup, type NavItem } from "./navItems";

export { isArrangeable };

/** How many screens can be pinned: past this the sidebar's top is all pins. */
export const MAX_PINNED = 12;

export interface ArrangedNav {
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
  items: readonly NavItem[] = NAV_ITEMS,
): ArrangedNav {
  const byRoute = new Map(items.map((i) => [i.to, i]));
  const pins = pinned
    .filter((to) => isArrangeable(to) && !hidden.includes(to))
    .map((to) => byRoute.get(to))
    .filter((i): i is NavItem => !!i);
  const shown = (i: NavItem) => !pins.includes(i) && (!isArrangeable(i.to) || !hidden.includes(i.to));
  const groups = groupNavItems(items)
    .map((g) => ({ section: g.section, items: g.items.filter(shown) }))
    .filter((g) => g.items.length > 0);
  return { pinned: pins, groups };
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
