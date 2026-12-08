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

/** The captures of `kind`, of one game when `game` is set (null: every game). */
export function filterCaptures(items: Capture[], kind: CaptureKind, game: string | null): Capture[] {
  return items.filter((c) => c.kind === kind && (game === null || c.game === game));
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
