/**
 * A game of the Collection, the pure parts: its status in words, the copies picked by default for
 * removal, and what to install next.
 */
import type { CollectionCopy, CollectionTitle, ExtraSet, TitleState } from "../api/collection";
import type { BadgeTone } from "./library";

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

/** Cmd+R (Mac) or Ctrl+R: the Collection scans its folders again. Not with Alt or Shift (those
 *  stay the system's). */
export function isScanAgainKey(e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">): boolean {
  return (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "r";
}

/** What "Install what's missing" would add, without the ones already on the install list. */
export function nextToInstall(t: CollectionTitle, active: Set<string>): { paths: string[]; size: number } {
  const paths = t.installNext.filter((p) => !active.has(p));
  const size = t.copies.filter((c) => paths.includes(c.path)).reduce((n, c) => n + c.size, 0);
  return { paths, size };
}
