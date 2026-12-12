/**
 * Screenshots and video clips: the pure parts of the Captures screen (lib/captures.test.ts).
 */
import type { Capture, CaptureKind } from "../api/engine";

/** The games that have captures of `kind`, by name, with how many each has. */
export function captureGames(items: Capture[], kind: CaptureKind): { game: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const c of items) {
    if (c.kind === kind) counts.set(c.game, (counts.get(c.game) ?? 0) + 1);
  }
  return [...counts.entries()]
    .map(([game, count]) => ({ game, count }))
    .sort((a, b) => a.game.localeCompare(b.game));
}

/** Where a game's captures are: the folder's name is the game's, near enough (the PS4 leaves
 *  signs like ® and : out of it). Screenshots before clips; null when there are none. */
export function capturesOfGame(items: Capture[], name: string): { kind: CaptureKind; game: string } | null {
  const plain = (s: string) => s.replace(/[™®©]/g, "").normalize("NFKD").replace(/[^\p{L}\p{N}]/gu, "").toLowerCase();
  const want = plain(name);
  if (!want) return null;
  for (const kind of ["photo", "video"] as const) {
    const found = items.find((c) => c.kind === kind && plain(c.game) === want);
    if (found) return { kind, game: found.game };
  }
  return null;
}

/** The captures of `kind`, of one game when `game` is set (null: every game). */
export function filterCaptures(items: Capture[], kind: CaptureKind, game: string | null): Capture[] {
  return items.filter((c) => c.kind === kind && (game === null || c.game === game));
}

/** How the captures are ordered. */
export type CaptureSort = "newest" | "oldest" | "largest" | "name";
export const CAPTURE_SORTS: readonly CaptureSort[] = ["newest", "oldest", "largest", "name"];

/** `items` in `sort` order (a copy); ties go by name. */
export function sortCaptures(items: readonly Capture[], sort: CaptureSort): Capture[] {
  const byName = (a: Capture, b: Capture) => a.name.localeCompare(b.name, undefined, { numeric: true });
  const cmp: Record<CaptureSort, (a: Capture, b: Capture) => number> = {
    newest: (a, b) => b.mtime - a.mtime || byName(a, b),
    oldest: (a, b) => a.mtime - b.mtime || byName(a, b),
    largest: (a, b) => b.size - a.size || byName(a, b),
    name: byName,
  };
  return [...items].sort(cmp[sort]);
}

/** The index `step` (+1 next, -1 previous) from `at` in a list of `count`, wrapping round. */
export function stepIndex(at: number, step: number, count: number): number {
  if (count <= 0) return -1;
  return (((at + step) % count) + count) % count;
}

/** A name every computer accepts for a file: no folder separators or characters Windows refuses. */
export function safeFileName(name: string): string {
  // eslint-disable-next-line no-control-regex
  const cleaned = name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_").replace(/[. ]+$/, "");
  return cleaned || "capture";
}

/** The file name each capture gets in one download folder: its own name, and when two share one,
 *  the later ones get " (2)", " (3)" before the extension. */
export function downloadNames(items: Capture[]): Map<string, string> {
  const used = new Set<string>();
  const out = new Map<string, string>();
  for (const c of items) {
    const base = safeFileName(c.name);
    const dot = base.lastIndexOf(".");
    const stem = dot > 0 ? base.slice(0, dot) : base;
    const ext = dot > 0 ? base.slice(dot) : "";
    let name = base;
    for (let n = 2; used.has(name.toLowerCase()); n++) name = `${stem} (${n})${ext}`;
    used.add(name.toLowerCase());
    out.set(c.path, name);
  }
  return out;
}

/** `name` in the folder `dir` on this computer, with the folder's own separator. */
export function joinLocal(dir: string, name: string): string {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.endsWith(sep) ? `${dir}${name}` : `${dir}${sep}${name}`;
}

/** What the Delete button shows for the selection. Only copies on a USB drive are deleted here
 *  (`deletable`); the PS4's own captures are deleted in its Capture Gallery. `shown`: the button is
 *  there (not with only the PS4's own picked, nor when nothing listed could be deleted). `why`:
 *  "none" when nothing picked can be deleted here, "some" when only part of it can, "" otherwise. */
export function deleteState(
  picked: number,
  pickedDeletable: number,
  anyDeletable: boolean,
): { shown: boolean; why: "" | "none" | "some" } {
  if (picked > 0 && pickedDeletable === 0) return { shown: false, why: "none" };
  if (picked > 0 && pickedDeletable < picked) return { shown: true, why: "some" };
  return { shown: picked > 0 || anyDeletable, why: "" };
}
