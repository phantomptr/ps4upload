/** A package's files as folders to walk through. Pure. */
import type { PackagedFile } from "../api/engine";

export interface PackageFolder {
  /** The folders in it: name, files under it, their bytes. */
  folders: { name: string; files: number; bytes: number }[];
  files: { name: string; path: string; size: number }[];
}

/** What is in `dir` ("" for the top, else "sce_sys" or "a/b"). */
export function folderOf(files: readonly PackagedFile[], dir: string): PackageFolder {
  const prefix = dir ? `${dir}/` : "";
  const folders = new Map<string, { files: number; bytes: number }>();
  const here: PackageFolder["files"] = [];
  for (const f of files) {
    if (!f.path.startsWith(prefix)) continue;
    const rest = f.path.slice(prefix.length);
    const cut = rest.indexOf("/");
    if (cut < 0) {
      here.push({ name: rest, path: f.path, size: f.size });
      continue;
    }
    const name = rest.slice(0, cut);
    const was = folders.get(name) ?? { files: 0, bytes: 0 };
    folders.set(name, { files: was.files + 1, bytes: was.bytes + f.size });
  }
  const by = (a: { name: string }, b: { name: string }) => a.name.localeCompare(b.name, undefined, { numeric: true });
  return { folders: [...folders].map(([name, v]) => ({ name, ...v })).sort(by), files: here.sort(by) };
}

/** The files whose path holds every word. */
export function findFiles(files: readonly PackagedFile[], query: string, most = 500): PackageFolder["files"] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return files
    .filter((f) => words.every((x) => f.path.toLowerCase().includes(x)))
    .slice(0, most)
    .map((f) => ({ name: f.path, path: f.path, size: f.size }));
}
