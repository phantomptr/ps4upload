/**
 * Make room (Clean Up): "I want 40 GiB on this drive" → what to clear or uninstall, ranked. Plain
 * data; after PS5Upload's space planner.
 *
 * Only two kinds of step are ever proposed:
 *  - leftover:  an upload that never finished, or a package file whose game (or that version of
 *               its update) is installed already;
 *  - uninstall: a game whose whole package the Collection has, so it can be installed again.
 * A game with no copy is never proposed. (A PS4 moves a game between its drives only from its own
 * Settings, so there is no "move" step.)
 */
import type { CollectionTitle } from "../api/collection";
import type { CleanupItem, ConsolePackage, Game, Volume } from "../api/engine";
import type { Played } from "../state/playTime";

export type SpaceDrive = "internal" | "extended";
export type SpaceStepKind = "leftover" | "uninstall";

export interface SpaceCandidate {
  /** Unique within one plan. */
  id: string;
  kind: SpaceStepKind;
  label: string;
  /** leftover: its path on the PS4; uninstall: the title ID. */
  target: string;
  /** What doing it frees. */
  bytes: number;
  /** When the app last saw the game running (ms); null when it never did. */
  lastPlayedMs: number | null;
}

export interface SpacePlan {
  /** Every candidate: leftovers, then uninstalls, each ranked. */
  candidates: SpaceCandidate[];
  selected: ReadonlySet<string>;
  /** How much has to be freed (0: it already fits). */
  shortBytes: number;
  freedBytes: number;
  /** Still missing with what is ticked. */
  missingBytes: number;
}

const GIB = 1024 ** 3;
const DAY_MS = 24 * 60 * 60 * 1000;

/** Coarse "last played" bands, oldest first. Unknown comes after games known to be a month old:
 *  the app only sees what is played while it runs. */
export function ageBand(lastPlayedMs: number | null, nowMs: number): number {
  if (!lastPlayedMs) return 2.5;
  const days = (nowMs - lastPlayedMs) / DAY_MS;
  if (days >= 90) return 1;
  if (days >= 30) return 2;
  if (days >= 7) return 3;
  return 4;
}

/** The drive's own room now; null when the PS4 does not list that drive. */
export function roomOn(volumes: readonly Volume[], drive: SpaceDrive): number | null {
  const paths = drive === "internal" ? ["/user", "/data"] : ["/mnt/ext0", "/mnt/ext1"];
  for (const p of paths) {
    const v = volumes.find((x) => x.path === p && x.total > 0);
    if (v) return v.free;
  }
  return null;
}

/** Whether the Collection can install the game again: it has the game's own package, all of it. An
 *  update or add-on, a cut-off file and a game folder (nothing installs that as it is) are not. */
export function hasFullCopy(t: Pick<CollectionTitle, "copies">): boolean {
  return t.copies.some((c) => c.kind === "game" && !c.folder && !c.incomplete);
}

export function spaceCandidates(o: {
  drive: SpaceDrive;
  /** The Clean Up scan's list. */
  leftovers: readonly CleanupItem[];
  /** The packages on the PS4, compared with what is installed. */
  packages: readonly ConsolePackage[];
  games: readonly Game[];
  /** The Collection's titles on this computer and its sources. */
  collection: readonly CollectionTitle[];
  played: Readonly<Record<string, Played>> | undefined;
  /** The title running now: never uninstalled under the player. */
  running: string | null;
  nowMs: number;
}): SpaceCandidate[] {
  const left: SpaceCandidate[] = [];
  if (o.drive === "internal") {
    const installed = new Set(
      o.packages.filter((p) => p.onPs4 === "installed" || p.onPs4 === "older_or_same").map((p) => p.path),
    );
    for (const i of o.leftovers) {
      if (!(i.size > 0)) continue;
      // A package that is not installed yet is not something to clear.
      if (i.kind !== "partial" && !(i.kind === "package" && installed.has(i.path))) continue;
      left.push({
        id: `leftover:${i.path}`,
        kind: "leftover",
        label: i.path.slice(i.path.lastIndexOf("/") + 1) || i.path,
        target: i.path,
        bytes: i.size,
        lastPlayedMs: null,
      });
    }
  }
  left.sort((a, b) => b.bytes - a.bytes || a.id.localeCompare(b.id));
  const owned = new Set(o.collection.filter(hasFullCopy).map((t) => t.titleId));
  const games: SpaceCandidate[] = o.games
    .filter((g) => g.location === o.drive && g.size > 0 && owned.has(g.titleId) && g.titleId !== o.running)
    .map((g) => ({
      id: `uninstall:${g.titleId}`,
      kind: "uninstall" as const,
      label: g.name || g.titleId,
      target: g.titleId,
      bytes: g.size,
      lastPlayedMs: o.played?.[g.titleId]?.lastSeen || null,
    }))
    .sort(
      (a, b) =>
        ageBand(a.lastPlayedMs, o.nowMs) - ageBand(b.lastPlayedMs, o.nowMs) || b.bytes - a.bytes || a.id.localeCompare(b.id),
    );
  return [...left, ...games];
}

/** From one group, in rank order, enough to cover `need`: one item that covers it alone, else as
 *  many as it takes, less any the rest already cover without. */
function pick(group: readonly SpaceCandidate[], need: number): SpaceCandidate[] {
  if (need <= 0) return [];
  const single = group.find((c) => c.bytes >= need);
  if (single) return [single];
  const taken: SpaceCandidate[] = [];
  let sum = 0;
  for (const c of group) {
    if (sum >= need) break;
    taken.push(c);
    sum += c.bytes;
  }
  for (let i = taken.length - 1; i >= 0; i--) {
    if (sum - taken[i].bytes >= need) {
      sum -= taken[i].bytes;
      taken.splice(i, 1);
    }
  }
  return taken;
}

/** The plan with these ticked. */
export function planWith(candidates: SpaceCandidate[], shortBytes: number, selected: ReadonlySet<string>): SpacePlan {
  const freedBytes = candidates.reduce((n, c) => (selected.has(c.id) ? n + c.bytes : n), 0);
  return { candidates, selected, shortBytes, freedBytes, missingBytes: Math.max(0, shortBytes - freedBytes) };
}

/** The plan proposed: leftovers first, then games, only for what is still short. */
export function planSpace(candidates: SpaceCandidate[], neededBytes: number, roomBytes: number): SpacePlan {
  const short = Math.max(0, neededBytes - Math.max(0, roomBytes));
  const selected = new Set<string>();
  let need = short;
  for (const kind of ["leftover", "uninstall"] as const) {
    for (const c of pick(
      candidates.filter((x) => x.kind === kind),
      need,
    )) {
      selected.add(c.id);
      need -= c.bytes;
    }
  }
  return planWith(candidates, short, selected);
}

/** GiB typed by a person → bytes. */
export function parseSizeGib(text: string): number | null {
  const n = Number(text.trim().replace(",", "."));
  return Number.isFinite(n) && n > 0 ? Math.round(n * GIB) : null;
}

/** Bytes → the GiB the size box shows (rounded up, so it never asks for less). */
export function gibText(bytes: number): string {
  return bytes > 0 ? String(Math.ceil((bytes / GIB) * 10) / 10) : "";
}

/** The Clean Up link that opens the planner with the size filled in. */
export function spacePlanLink(neededBytes: number): string {
  return `/cleanup?plan=1${neededBytes > 0 ? `&need=${Math.round(neededBytes)}` : ""}`;
}
