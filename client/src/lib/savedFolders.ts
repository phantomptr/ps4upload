/**
 * Folders on the PS4 a person saved in Files, to upload to again with one press. The same for
 * every PS4, and shared between the browsers of one server (state/sharedPrefs).
 */
import { safeGetItem, safeSetItem } from "./safeStorage";

export const SAVED_FOLDERS_KEY = "ps4upload.files.folders.v1";
/** A row of chips, not a file manager. */
export const SAVED_FOLDERS_MAX = 12;

/** A whole path on the PS4 that names a folder. */
const ok = (p: unknown): p is string =>
  typeof p === "string" && /^\/[^/]/.test(p) && p.length <= 512 && !p.split("/").some((n) => n === "." || n === "..");

/** The saved folders in the order they were saved; anything unreadable is left out. */
export function readSavedFolders(): string[] {
  try {
    const v = JSON.parse(safeGetItem(SAVED_FOLDERS_KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? [...new Set(v.filter(ok))].slice(0, SAVED_FOLDERS_MAX) : [];
  } catch {
    return [];
  }
}

/** Saves `path`, or takes it off when it is saved. The new list (the old one when it is full, or
 *  `path` is no folder). */
export function toggleSavedFolder(path: string): string[] {
  const list = readSavedFolders();
  const has = list.includes(path);
  if (!has && (!ok(path) || list.length >= SAVED_FOLDERS_MAX)) return list;
  const next = has ? list.filter((p) => p !== path) : [...list, path];
  safeSetItem(SAVED_FOLDERS_KEY, JSON.stringify(next));
  return next;
}
