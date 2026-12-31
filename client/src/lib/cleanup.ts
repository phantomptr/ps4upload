/**
 * Cleanup: the pure parts of its screen (lib/cleanup.test.ts). The engine's scan lists leftovers
 * in the PS4's data folder: package files, unfinished uploads and empty folders.
 */
import type { CleanupItem, CleanupKind } from "../api/engine";

export const CLEANUP_KINDS: readonly CleanupKind[] = ["package", "partial", "empty_folder"];

/** The leftovers of each kind, in the engine's order (largest first). */
export function groupLeftovers(items: CleanupItem[]): { kind: CleanupKind; items: CleanupItem[]; bytes: number }[] {
  return CLEANUP_KINDS.map((kind) => {
    const of = items.filter((i) => i.kind === kind);
    return { kind, items: of, bytes: of.reduce((n, i) => n + i.size, 0) };
  }).filter((g) => g.items.length > 0);
}

/** The leftovers of one game; `titleId` null: those of no game for certain. */
export interface LeftoverGroup {
  titleId: string | null;
  items: CleanupItem[];
  bytes: number;
}

/** The leftovers by the game they belong to, the most space first, and last the ones the engine
 *  could not say a game of. */
export function leftoversByGame(items: CleanupItem[]): LeftoverGroup[] {
  const by = new Map<string | null, CleanupItem[]>();
  for (const i of items) {
    const id = i.titleId ?? null;
    by.set(id, [...(by.get(id) ?? []), i]);
  }
  return [...by]
    .map(([titleId, of]) => ({ titleId, items: of, bytes: of.reduce((n, i) => n + i.size, 0) }))
    .sort((a, b) => Number(a.titleId === null) - Number(b.titleId === null) || b.bytes - a.bytes);
}

/** How many are picked and the space they take. */
export function pickedTotal(items: CleanupItem[], picked: ReadonlySet<string>): { count: number; bytes: number } {
  let count = 0;
  let bytes = 0;
  for (const i of items) {
    if (picked.has(i.path)) {
      count++;
      bytes += i.size;
    }
  }
  return { count, bytes };
}

/** The list once `gone` were deleted. */
export function withoutPaths(items: CleanupItem[], gone: ReadonlySet<string>): CleanupItem[] {
  return items.filter((i) => !gone.has(i.path));
}

/** The name to show: the last part of the path. */
export function leafName(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  return trimmed.slice(trimmed.lastIndexOf("/") + 1) || path;
}
