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
