/**
 * The folders opened lately in Files, per PS4 (the path bar's Recent list, like the sibling
 * app's): newest first, at most RECENT_MAX, the root left out. Kept on this device.
 */
import { safeGetItem, safeSetItem } from "./safeStorage";

export const RECENT_MAX = 8;
const key = (addr: string) => `ps4upload.files.recent.${addr}`;

export function withRecent(list: readonly string[], path: string): string[] {
  if (!path || path === "/") return [...list];
  return [path, ...list.filter((p) => p !== path)].slice(0, RECENT_MAX);
}

/** A folder opened from inside another this soon after it: the other was a step on the way. */
export const STEP_MS = 10_000;

/** The folder opened last, when, and whether that put it on the list (one that was on it before is a
 *  place the person goes back to, and is never taken off as a step). */
export interface OpenedFolder {
  path: string;
  at: number;
  added: boolean;
}

/** The list with `path` just opened. Opening one deep folder put every folder above it on the list,
 *  and eight steps of the way pushed out the places it is for: a deeper folder takes the place of
 *  the one it was opened from. */
export function openedFolder(
  list: readonly string[],
  path: string,
  last: OpenedFolder | null,
  now = Date.now(),
): { list: string[]; last: OpenedFolder } {
  const step = last?.added && now - last.at < STEP_MS && path.startsWith(`${last.path}/`) ? last.path : null;
  return {
    list: withRecent(
      list.filter((p) => p !== step),
      path,
    ),
    last: { path, at: now, added: last?.path === path ? last.added : !list.includes(path) },
  };
}

export function loadRecent(addr: string): string[] {
  try {
    const v = JSON.parse(safeGetItem(key(addr)) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((p): p is string => typeof p === "string").slice(0, RECENT_MAX) : [];
  } catch {
    return [];
  }
}

export function saveRecent(addr: string, list: readonly string[]): void {
  safeSetItem(key(addr), JSON.stringify(list));
}
