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
