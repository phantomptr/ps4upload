// The Files list's sorting, selection and keyboard map, kept apart from the screen so they can be
// tested on their own.

export type SortKey = "name" | "size" | "date";
export type SortDir = "asc" | "desc";
export interface SortOrder {
  key: SortKey;
  dir: SortDir;
}

export const DEFAULT_SORT: SortOrder = { key: "name", dir: "asc" };

interface Sortable {
  name: string;
  kind: string;
  size: number;
  mtime: number;
}

const byName = (a: Sortable, b: Sortable) =>
  a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" });

/** Folders first, then the rest, each by the column asked for; ties go by name (A to Z). */
export function sortFiles<T extends Sortable>(entries: readonly T[], order: SortOrder): T[] {
  const sign = order.dir === "asc" ? 1 : -1;
  return [...entries].sort((a, b) => {
    const ad = a.kind === "dir" ? 0 : 1;
    const bd = b.kind === "dir" ? 0 : 1;
    if (ad !== bd) return ad - bd;
    let c: number;
    if (order.key === "size") c = a.size - b.size;
    else if (order.key === "date") c = a.mtime - b.mtime;
    else c = byName(a, b);
    return c !== 0 ? c * sign : byName(a, b);
  });
}

/** A click on a column: the same column turns around; another starts A to Z, small to big, old
 *  to new. */
export function nextSort(current: SortOrder, key: SortKey): SortOrder {
  if (current.key === key) return { key, dir: current.dir === "asc" ? "desc" : "asc" };
  return { key, dir: "asc" };
}

/** The saved order ("size:desc"), or the default when what was saved is not one. */
export function parseSort(saved: string | null): SortOrder {
  if (!saved) return DEFAULT_SORT;
  const [key, dir] = saved.split(":");
  if ((key === "name" || key === "size" || key === "date") && (dir === "asc" || dir === "desc")) return { key, dir };
  return DEFAULT_SORT;
}

/**
 * The selection after a click on a row's box. A plain click adds or takes away that row; with
 * Shift held, every row from the last one clicked (the anchor) to this one is added.
 */
export function toggleSelection(
  selected: ReadonlySet<string>,
  names: readonly string[],
  name: string,
  opts: { shift?: boolean; anchor?: string | null } = {},
): Set<string> {
  const next = new Set(selected);
  if (opts.shift && opts.anchor && opts.anchor !== name) {
    const a = names.indexOf(opts.anchor);
    const b = names.indexOf(name);
    if (a >= 0 && b >= 0) {
      const [from, to] = a < b ? [a, b] : [b, a];
      for (let i = from; i <= to; i++) next.add(names[i]);
      return next;
    }
  }
  if (next.has(name)) next.delete(name);
  else next.add(name);
  return next;
}

/** Keeps only the names still in the list (after a reload or a delete). */
export function pruneSelection(selected: ReadonlySet<string>, names: readonly string[]): Set<string> {
  const here = new Set(names);
  return new Set([...selected].filter((n) => here.has(n)));
}

export type FilesKeyAction =
  | "select-all"
  | "copy"
  | "cut"
  | "paste"
  | "delete"
  | "rename"
  | "refresh"
  | "up"
  | "open"
  | "clear";

export interface KeyLike {
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
}

/** What a key press does on the Files list, or null for none. `mac`: ⌘ is the modifier, else
 *  Ctrl. The caller skips presses made while typing or with a window open over the list. */
export function filesKeyAction(e: KeyLike, mac: boolean): FilesKeyAction | null {
  if (e.altKey) return null;
  const mod = mac ? !!e.metaKey && !e.ctrlKey : !!e.ctrlKey && !e.metaKey;
  if (mod) {
    if (e.shiftKey) return null;
    switch (e.key.toLowerCase()) {
      case "a":
        return "select-all";
      case "c":
        return "copy";
      case "x":
        return "cut";
      case "v":
        return "paste";
      case "r":
        return "refresh";
      case "backspace":
        // A Mac's Delete key is Backspace: ⌘ + Delete deletes, as in its own file windows.
        return "delete";
    }
    return null;
  }
  if (e.ctrlKey || e.metaKey) return null;
  switch (e.key) {
    case "Delete":
      return "delete";
    case "F2":
      return "rename";
    case "F5":
      return "refresh";
    case "Backspace":
      return e.shiftKey ? null : "up";
    case "Enter":
      return e.shiftKey ? null : "open";
    case "Escape":
      return "clear";
  }
  return null;
}

/** A key pressed in a field is the field's own. */
export function typingIn(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  const tag = el?.tagName?.toLowerCase();
  return tag === "input" || tag === "textarea" || tag === "select" || !!el?.isContentEditable;
}

/** Enter and Space on a focused button or link press that control; the list leaves them be. */
export function pressesControl(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  const tag = el?.tagName?.toLowerCase();
  return tag === "button" || tag === "a" || el?.getAttribute?.("role") === "menuitem";
}

/** What the clipboard holds: names in a PS4 folder, to copy or to move on paste. */
export interface FilesClip {
  op: "copy" | "cut";
  dir: string;
  names: string[];
}
