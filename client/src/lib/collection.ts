/**
 * The Collection screen's pure parts: filters, sorting, each game's status in words, the copies
 * picked by default for removal, and the folders it starts from.
 */
import type { CollectionCopy, CollectionTitle, ExtraSet, TitleState } from "../api/collection";
import type { BadgeTone } from "./library";

export type CollectionFilter = "all" | "on_ps4" | "update_available" | "not_installed" | "extras";
export type CollectionSort = "name" | "size";

/** The game fits the filter. */
export function matchesCollectionFilter(t: CollectionTitle, filter: CollectionFilter): boolean {
  switch (filter) {
    case "on_ps4":
      return !!t.installed;
    case "update_available":
      return t.state === "update_available" || t.missingAddOns > 0;
    case "not_installed":
      return t.state === "not_installed";
    case "extras":
      return t.copies.some((c) => !!c.extra);
    default:
      return true;
  }
}

/** The games that match every search word (name, title ID, a copy's file name or content ID)
 *  and the filter, sorted. */
export function filterTitles(
  titles: CollectionTitle[],
  query: string,
  filter: CollectionFilter,
  sort: CollectionSort = "name",
  locale?: string,
): CollectionTitle[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const out = titles.filter((t) => {
    if (!matchesCollectionFilter(t, filter)) return false;
    if (!words.length) return true;
    const hay = `${t.name} ${t.titleId} ${t.copies.map((c) => `${c.file} ${c.contentId}`).join(" ")}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
  const byName = (a: CollectionTitle, b: CollectionTitle) =>
    a.name.localeCompare(b.name, locale, { sensitivity: "base", numeric: true }) || a.titleId.localeCompare(b.titleId);
  out.sort(sort === "size" ? (a, b) => b.size - a.size || byName(a, b) : byName);
  return out;
}

export interface StateBadge {
  key: string;
  tone: BadgeTone;
  params?: Record<string, string>;
}

const STATE_KEYS: Record<TitleState, { key: string; tone: BadgeTone }> = {
  up_to_date: { key: "collection_state_up_to_date", tone: "muted" },
  update_available: { key: "collection_state_update", tone: "good" },
  not_installed: { key: "collection_state_not_installed", tone: "accent" },
  needs_game: { key: "collection_state_needs_game", tone: "warn" },
  on_ps4_only: { key: "collection_state_on_ps4_only", tone: "muted" },
  unknown: { key: "collection_state_unknown", tone: "muted" },
};

/** The game's status in words; an update's version when it has one to offer. */
export function stateBadge(t: CollectionTitle): StateBadge | null {
  if (t.state === "unknown") return null;
  const b = STATE_KEYS[t.state];
  if (t.state === "update_available" && t.newestVersion) {
    return { key: "collection_state_update_to", tone: b.tone, params: { version: t.newestVersion } };
  }
  return { ...b };
}

/** The i18n key of a copy's extra reason. */
export function extraKey(c: Pick<CollectionCopy, "extra">): string | null {
  if (c.extra === "same") return "collection_extra_same";
  if (c.extra === "older") return "collection_extra_older";
  return null;
}

/** The copies picked at first in the extra copies dialog: the same package kept elsewhere, never
 *  an older version (that one may still be wanted). */
export function defaultPicks(sets: ExtraSet[]): Set<string> {
  return new Set(sets.filter((s) => s.reason === "same").flatMap((s) => s.extra.map((e) => e.path)));
}

/** The size of the picked copies. */
export function pickedBytes(sets: ExtraSet[], picked: Set<string>): number {
  let n = 0;
  for (const s of sets) for (const e of s.extra) if (picked.has(e.path)) n += e.size;
  return n;
}

/** The folders to give the Collection the first time it opens: the Library's, when the
 *  Collection has none yet and was never set up. Null: leave them as they are. */
export function seedFolders(collection: string[], library: string[], seededBefore: boolean): string[] | null {
  if (seededBefore || collection.length > 0 || library.length === 0) return null;
  return library;
}

/** What "Install what's missing" would add, without the ones already on the install list. */
/** Cmd+R (Mac) or Ctrl+R: the Collection scans its folders again. Not with Alt or Shift (those
 *  stay the system's). */
export function isScanAgainKey(e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">): boolean {
  return (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "r";
}

export function nextToInstall(t: CollectionTitle, active: Set<string>): { paths: string[]; size: number } {
  const paths = t.installNext.filter((p) => !active.has(p));
  const size = t.copies.filter((c) => paths.includes(c.path)).reduce((n, c) => n + c.size, 0);
  return { paths, size };
}
