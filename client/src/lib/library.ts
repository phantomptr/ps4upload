/**
 * Packages on this computer, the pure parts: the status badge each gets, whether it can be
 * installed, its kind in words, and the lists of folders that are remembered.
 */
import type { LibraryKind, LibraryPackage } from "../api/engine";

export type BadgeTone = "good" | "accent" | "muted" | "warn";

export interface LibraryBadge {
  key: string;
  tone: BadgeTone;
  params?: Record<string, string>;
}

/** The status badge in words, or null when the scan was made without a PS4. */
export function libraryBadge(p: LibraryPackage, installedVersion: string): LibraryBadge | null {
  switch (p.onPs4) {
    case "not_installed":
      return { key: "library_badge_not_on_ps4", tone: "accent" };
    case "installed":
      return { key: "library_badge_on_ps4", tone: "muted" };
    case "newer":
      return installedVersion
        ? { key: "library_badge_newer_than", tone: "good", params: { version: installedVersion } }
        : { key: "library_badge_newer", tone: "good" };
    case "older_or_same":
      return { key: "library_badge_has_newer", tone: "muted" };
    case "needs_game":
      return { key: "library_badge_needs_game", tone: "warn" };
    default:
      return null;
  }
}

/** Install is offered ("yes"), offered but turned off because the game isn't on the PS4
 *  ("needs_game"), or not offered: the PS4 already has this or newer. */
export function installOffer(p: LibraryPackage): "yes" | "needs_game" | "no" {
  if (p.onPs4 === "older_or_same") return "no";
  if (p.onPs4 === "needs_game") return "needs_game";
  return "yes";
}

/** The i18n key of a package's kind in words. */
export function kindKey(kind: LibraryKind): string {
  switch (kind) {
    case "game":
      return "install_kind_game";
    case "update":
      return "install_kind_update";
    case "addon":
      return "install_kind_addon";
    default:
      return "library_kind_other";
  }
}

/** The remembered folders, read back: a JSON list of non-empty strings, anything else is none. */
export function parseFolders(raw: string | null): string[] {
  if (!raw) return [];
  try {
    const v: unknown = JSON.parse(raw);
    if (!Array.isArray(v)) return [];
    return uniqueFolders(v.filter((x): x is string => typeof x === "string"));
  } catch {
    return [];
  }
}

/** Trimmed, non-empty, each once, in order. */
export function uniqueFolders(list: string[]): string[] {
  const out: string[] = [];
  for (const raw of list) {
    const f = raw.trim();
    if (f && !out.includes(f)) out.push(f);
  }
  return out;
}
