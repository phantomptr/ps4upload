/** The order of "This computer" in Files: by name, or what changed last on top. Folders always
 *  come first. Pure (lib/localSort.test.ts). */
import type { LocalEntry } from "../api/engine";

export type LocalSort = "name" | "newest";

export function parseLocalSort(v: string | null): LocalSort {
  return v === "newest" ? "newest" : "name";
}

export function sortLocal(entries: LocalEntry[], by: LocalSort): LocalEntry[] {
  return [...entries].sort(
    (a, b) =>
      Number(b.kind === "dir") - Number(a.kind === "dir") ||
      (by === "newest" ? b.mtime - a.mtime : 0) ||
      a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true }),
  );
}
