/**
 * A game page's tabs (Overview, Cheats, Saves, Add-ons, Updates) and what they say about an install while it
 * runs and right after it, before the PS4 has been read again. Pure (lib/gameTabs.test.ts).
 */
import type { CollectionAddOn, CollectionCopy, CollectionTitle } from "../api/collection";
import { isBusy, type InstallItem } from "./install";
import { compareVersions } from "./version";

export type GameTab = "overview" | "cheats" | "saves" | "addons" | "updates";
export const GAME_TABS: readonly GameTab[] = ["overview", "cheats", "saves", "addons", "updates"];

/** The tab a `?tab=` asks for, else Overview. */
export function gameTab(value: string | null | undefined): GameTab {
  return GAME_TABS.find((t) => t === value) ?? "overview";
}

/** Where a package's install is: waiting for its turn, running, or neither. */
export type InstallPhase = "waiting" | "installing" | null;

/** This PS4's installs under way, by package path, whichever screen started them. */
export function installPhases(items: InstallItem[], addr: string | undefined): Map<string, InstallPhase> {
  const out = new Map<string, InstallPhase>();
  for (const i of items) {
    if (i.addr !== addr) continue;
    if (isBusy(i)) out.set(i.path, "installing");
    else if (i.state === "waiting" && !out.has(i.path)) out.set(i.path, "waiting");
  }
  return out;
}

/** The finished installs (their queue ids): a read of the PS4 that starts now shows them. */
export function doneIds(items: InstallItem[]): Set<string> {
  return new Set(items.filter((i) => i.state === "done").map((i) => i.id));
}

/** The packages that finished installing here since the PS4 was read: seen under way (`followed`)
 *  and not among those the read already shows (`read`). An install that ended before the page
 *  opened says nothing: what it put there may be gone again. */
export function justInstalled(
  items: InstallItem[],
  addr: string | undefined,
  followed: ReadonlySet<string>,
  read: ReadonlySet<string>,
): Set<string> {
  return new Set(
    items
      .filter((i) => i.addr === addr && i.state === "done" && followed.has(i.id) && !read.has(i.id))
      .map((i) => i.path),
  );
}

/** The game as it is once the packages in `paths` are on the PS4. */
export function withInstalled(t: CollectionTitle, paths: ReadonlySet<string>): CollectionTitle {
  const done = t.copies.filter((c) => paths.has(c.path));
  if (done.length === 0) return t;
  const game = done.find((c) => c.kind === "game");
  let version = t.installed?.version ?? game?.version ?? "";
  for (const c of done)
    if (c.kind === "update" && c.version && (!version || (compareVersions(c.version, version) ?? 0) > 0)) version = c.version;
  const addons = new Set(done.filter((c) => c.kind === "addon").map((c) => c.contentId));
  const added = t.addOns.filter((a) => addons.has(a.contentId) && a.installed !== true).length;
  const has = t.installed ?? (game ? { version, location: "", size: game.size, addOns: 0 } : undefined);
  const now = (c: CollectionCopy): CollectionCopy => {
    if (c.kind === "addon") return addons.has(c.contentId) ? { ...c, onPs4: "installed" } : c;
    if (!has) return c;
    if (c.kind === "game") return { ...c, onPs4: "installed" };
    if (c.kind === "update" && c.version)
      return { ...c, onPs4: (compareVersions(c.version, version) ?? 0) > 0 ? "newer" : "older_or_same" };
    return c;
  };
  const installNext = t.installNext.filter((p) => !paths.has(p));
  return {
    ...t,
    ...(has && installNext.length === 0 ? { state: "up_to_date" as const } : {}),
    ...(has ? { installed: { ...has, version, addOns: has.addOns + added } } : {}),
    copies: t.copies.map(now),
    addOns: t.addOns.map((a) => (addons.has(a.contentId) ? { ...a, installed: true } : a)),
    missingAddOns: Math.max(0, t.missingAddOns - added),
    installNext,
  };
}

/** The game without the add-ons just deleted from the PS4. */
export function withoutAddOns(t: CollectionTitle, gone: ReadonlySet<string>): CollectionTitle {
  if (gone.size === 0) return t;
  return {
    ...t,
    addOns: t.addOns
      .filter((a) => a.owned || !gone.has(a.contentId))
      .map((a) => (gone.has(a.contentId) ? { ...a, installed: false } : a)),
    copies: t.copies.map((c) => (c.kind === "addon" && gone.has(c.contentId) ? { ...c, onPs4: "not_installed" } : c)),
  };
}

/** The add-ons as the tab lists them: on the PS4, not on it, or not known (no PS4 to ask). */
export function addOnSections(addOns: CollectionAddOn[]): {
  installed: CollectionAddOn[];
  missing: CollectionAddOn[];
  unknown: CollectionAddOn[];
} {
  return {
    installed: addOns.filter((a) => a.installed === true),
    missing: addOns.filter((a) => a.installed === false),
    unknown: addOns.filter((a) => a.installed === undefined),
  };
}

/** The game's update packages, newest first. */
export function updateCopies(copies: CollectionCopy[]): CollectionCopy[] {
  return copies
    .filter((c) => c.kind === "update")
    .sort((a, b) => b.version.localeCompare(a.version, undefined, { numeric: true }));
}

/** The package that installs an add-on: the newest copy of it. */
export function addOnCopy(copies: CollectionCopy[], contentId: string): CollectionCopy | undefined {
  const mine = copies.filter((c) => c.kind === "addon" && c.contentId === contentId);
  return mine.find((c) => c.newest) ?? mine[0];
}
