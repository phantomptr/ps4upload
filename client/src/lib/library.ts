/**
 * The Library screen's pure parts: the folders it remembers, packages grouped by game, the
 * filters, the status badge each package gets and what "Install all" would add.
 */
import type { Game, LibraryKind, LibraryPackage, LibraryScan } from "../api/engine";

export type LibraryFilter = "all" | "missing" | "newer";

/** Packages of one game (one title ID). */
export interface LibraryGroup {
  /** The title ID; a package without one is its own group, keyed by its path. */
  key: string;
  titleId: string;
  name: string;
  /** The game is installed on the PS4 (it is in the PS4's games list). */
  installed: boolean;
  /** The version the PS4 runs ("" when not installed or not known). */
  installedVersion: string;
  packages: LibraryPackage[];
}

/** Several folders scanned: every package once (by path), the unreadable files, and the folders
 *  that had more packages than were read. */
export function mergeScans(scans: LibraryScan[]): {
  packages: LibraryPackage[];
  unreadable: { path: string; why: string }[];
  truncated: string[];
} {
  const seen = new Set<string>();
  const packages: LibraryPackage[] = [];
  const unreadable: { path: string; why: string }[] = [];
  const unreadableSeen = new Set<string>();
  const truncated: string[] = [];
  for (const s of scans) {
    for (const p of s.packages) {
      if (seen.has(p.path)) continue;
      seen.add(p.path);
      packages.push(p);
    }
    for (const u of s.unreadable) {
      if (unreadableSeen.has(u.path)) continue;
      unreadableSeen.add(u.path);
      unreadable.push(u);
    }
    if (s.truncated) truncated.push(s.dir);
  }
  return { packages, unreadable, truncated };
}

const KIND_ORDER: Record<LibraryKind, number> = { game: 0, update: 1, addon: 2, other: 3 };

/** Newest first ("01.10" before "01.09"); versions that aren't numbers compare as text. */
function compareVersionsDesc(a: string, b: string): number {
  return b.localeCompare(a, undefined, { numeric: true });
}

/** Packages grouped by title ID, named from the game package's title, else any package's title,
 *  else the PS4's games list, else the title ID; sorted by name. In a group: the game, then
 *  updates (newest first), add-ons, anything else. */
export function groupPackages(packages: LibraryPackage[], games: Game[], locale?: string): LibraryGroup[] {
  const byTitle = new Map<string, Game>(games.map((g) => [g.titleId, g]));
  const groups = new Map<string, LibraryGroup>();
  for (const p of packages) {
    const key = p.titleId || p.path;
    let g = groups.get(key);
    if (!g) {
      const game = p.titleId ? byTitle.get(p.titleId) : undefined;
      g = {
        key,
        titleId: p.titleId,
        name: "",
        installed: !!game,
        installedVersion: game?.version ?? "",
        packages: [],
      };
      groups.set(key, g);
    }
    g.packages.push(p);
  }
  const out = [...groups.values()];
  for (const g of out) {
    g.packages.sort(
      (a, b) =>
        KIND_ORDER[a.kind] - KIND_ORDER[b.kind] ||
        compareVersionsDesc(a.version, b.version) ||
        a.file.localeCompare(b.file),
    );
    const gamePkg = g.packages.find((p) => p.kind === "game" && p.title);
    const anyTitle = g.packages.find((p) => p.title);
    g.name =
      gamePkg?.title ||
      (g.titleId ? byTitle.get(g.titleId)?.name : undefined) ||
      anyTitle?.title ||
      g.titleId ||
      g.packages[0].file;
  }
  out.sort(
    (a, b) =>
      a.name.localeCompare(b.name, locale, { sensitivity: "base", numeric: true }) || a.key.localeCompare(b.key),
  );
  return out;
}

/** The package fits the filter: everything, not on the PS4, or an update newer than the PS4's. */
export function matchesFilter(p: LibraryPackage, filter: LibraryFilter): boolean {
  if (filter === "missing") return p.onPs4 === "not_installed";
  if (filter === "newer") return p.onPs4 === "newer";
  return true;
}

/** The groups and packages that match the search words (game name, title ID, package title, file
 *  name, content ID) and the filter; a group with no package left is left out. */
export function filterGroups(groups: LibraryGroup[], query: string, filter: LibraryFilter): LibraryGroup[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const out: LibraryGroup[] = [];
  for (const g of groups) {
    const packages = g.packages.filter((p) => {
      if (!matchesFilter(p, filter)) return false;
      if (!words.length) return true;
      const hay = `${g.name} ${g.titleId} ${p.title} ${p.file} ${p.contentId}`.toLowerCase();
      return words.every((w) => hay.includes(w));
    });
    if (packages.length) out.push({ ...g, packages });
  }
  return out;
}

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

/** What "Install all" adds from `groups` (the ones the search shows, before the filter): the
 *  updates newer than the PS4's, or everything not on the PS4. "Not on the PS4" also takes the
 *  updates and add-ons of a game it installs (their game isn't on the PS4 yet; the list installs
 *  the game first, since a group keeps its game package first). */
export function bulkTargets(
  groups: LibraryGroup[],
  which: "newer" | "missing",
): { paths: string[]; count: number; size: number } {
  const paths: string[] = [];
  let size = 0;
  for (const g of groups) {
    const gameComing = g.packages.some((p) => p.kind === "game" && p.onPs4 === "not_installed");
    for (const p of g.packages) {
      const take =
        which === "newer"
          ? p.onPs4 === "newer"
          : p.onPs4 === "not_installed" || (gameComing && p.onPs4 === "needs_game");
      if (!take) continue;
      paths.push(p.path);
      size += p.size;
    }
  }
  return { paths, count: paths.length, size };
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
