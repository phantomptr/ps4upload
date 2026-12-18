/**
 * Make package (screens/Workshop): the pure parts. Which sentence says why a package
 * can't be made, how a build's stage and end read, where Library's buttons lead, and how a
 * build's progress shows in Activity. lib/packageBuild.test.ts covers them.
 */
import type { BuildStage, BuildState, LibraryPackage, PackageInspection } from "../api/engine";
import type { ActivityOutcome } from "./activity";

/** The engine's `why_code` (and a refused build's reason) in words; null for one it doesn't
 *  know, which then shows the engine's own words. */
const WHY_KEYS: Readonly<Record<string, string>> = {
  needs_game: "mkpkg_why_needs_game",
  addon: "mkpkg_why_addon",
  licence: "mkpkg_why_licence",
  update_package: "mkpkg_why_update_package",
  not_an_update: "mkpkg_why_not_an_update",
  delta_update: "mkpkg_why_delta_update",
  not_a_pair: "mkpkg_why_not_a_pair",
  not_a_game: "mkpkg_why_not_a_game",
  unreadable: "mkpkg_why_unreadable",
};

export function whyKey(code: string | undefined): string | null {
  return (code && WHY_KEYS[code]) || null;
}

/** Every reason this screen words (errorText maps them too). */
export const PACKAGE_REASON_KEYS: Readonly<Record<string, string>> = {
  ...WHY_KEYS,
  no_space: "mkpkg_err_no_space",
};

const STAGE_KEYS: Record<BuildStage, string> = {
  write: "mkpkg_stage_write",
  hash: "mkpkg_stage_hash",
  verify: "mkpkg_stage_verify",
  move: "fpkg.stage.move",
};

export function stageKey(stage: BuildStage): string {
  return STAGE_KEYS[stage];
}

/** How a build's end shows in Activity ("stopped" for one stopped, and for one still running,
 *  which a caller never asks about). */
export function buildOutcome(state: BuildState): Exclude<ActivityOutcome, "running"> {
  switch (state) {
    case "done":
      return "done";
    case "failed":
      return "failed";
    default:
      return "stopped";
  }
}

/** A build's progress as Activity's bytes: its share of the game's bytes (at least 1, so the bar
 *  shows while nothing is known). */
export function buildBytes(progress: number, bytes: number): { bytes: number; totalBytes: number } {
  const total = Math.max(1, bytes);
  return { bytes: Math.round(Math.min(1, Math.max(0, progress)) * total), totalBytes: total };
}

/** Where Make package opens with this source (and update) filled in. */
export function makePackageLink(source: string, update?: string): string {
  const p = new URLSearchParams();
  if (source) p.set("source", source);
  if (update) p.set("update", update);
  const qs = p.toString();
  return qs ? `/workshop?${qs}` : "/workshop";
}

/** What Library's "Make package" opens for a package of a title's group: a game as the source;
 *  an update with the game of the same title (its highest version) as the source; null for an
 *  add-on or anything else. */
export function packageLinkFor(pkg: LibraryPackage, group: readonly LibraryPackage[]): string | null {
  if (pkg.kind === "game") return makePackageLink(pkg.path);
  if (pkg.kind !== "update") return null;
  const games = group.filter((p) => p.kind === "game" && p.titleId === pkg.titleId);
  games.sort((a, b) => b.version.localeCompare(a.version, undefined, { numeric: true }));
  return makePackageLink(games[0]?.path ?? "", pkg.path);
}

/** Whether "This is the whole game" is offered: a folder (not a package) whose param.sfo says
 *  update, with no update chosen. A game dumped with its update installed says that; an update
 *  package holds only the files that changed, so it never is. */
export function wholeGameOffered(i: PackageInspection | null): boolean {
  return !!i && i.kind === "patch" && !i.package && !i.update;
}
