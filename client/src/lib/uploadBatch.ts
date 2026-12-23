/** Upload & Install with several sources: the review list. What each source is, and what adding
 *  the list does with it. Pure. */
import type { FsEntry, LocalEntry } from "../api/engine";
import { isArchivePath } from "./archive";
import { isPackageLink } from "./install";
import { comesWithFirstPart, isInstallPath } from "./pkgParts";
import { localBaseName } from "./ps4Path";

export type SourceKind = "package" | "archive" | "folder" | "file";
/** A package: installed, or copied as a file. An archive: unpacked on the way, or sent as it is. */
export type SourceChoice = "install" | "copy" | "unpack" | "as-is";

export interface BatchRow {
  path: string;
  include: boolean;
  choice: SourceChoice | null;
}

export function kindOf(path: string, found?: LocalEntry): SourceKind {
  if (isPackageLink(path) || isInstallPath(path)) return "package";
  if (found?.kind === "dir") return "folder";
  return isArchivePath(path) ? "archive" : "file";
}

/** The choices a source has, the usual one first; a link can only be installed. */
export function choicesFor(path: string): SourceChoice[] {
  if (isPackageLink(path)) return [];
  if (isInstallPath(path)) return ["install", "copy"];
  return isArchivePath(path) ? ["unpack", "as-is"] : [];
}

/** More sources on the list: each once, what is there stays as it was set. The later parts of a
 *  package are not ticked: they install with its first part. */
export function addRows(rows: readonly BatchRow[], paths: readonly string[]): BatchRow[] {
  const out = [...rows];
  const all = [...rows.map((r) => r.path), ...paths];
  for (const path of paths) {
    if (out.some((r) => r.path === path)) continue;
    out.push({ path, include: !comesWithFirstPart(path, all), choice: isPackageLink(path) ? "install" : (choicesFor(path)[0] ?? null) });
  }
  return out;
}

export interface BatchPlan {
  /** Packages for the install list. */
  install: string[];
  /** Uploaded as they are into the folder. */
  upload: string[];
  /** Archives unpacked into the folder, asked about one after another. */
  unpack: string[];
}

export function batchPlan(rows: readonly BatchRow[]): BatchPlan {
  const on = rows.filter((r) => r.include);
  const pick = (...c: (SourceChoice | null)[]) => on.filter((r) => c.includes(r.choice)).map((r) => r.path);
  return { install: pick("install"), upload: pick("copy", "as-is", null), unpack: pick("unpack") };
}

/** Sources that would land on one name in the folder: only one of them can be there. */
export function sameNames(upload: readonly string[]): ReadonlySet<string> {
  const seen = new Map<string, string>();
  const out = new Set<string>();
  for (const path of upload) {
    const name = localBaseName(path).toLowerCase();
    const first = seen.get(name);
    if (first === undefined) seen.set(name, path);
    else out.add(first).add(path);
  }
  return out;
}

/** What the folder already has under this source's name. */
export function alreadyThere(path: string, here: ReadonlyMap<string, FsEntry["kind"]> | null): boolean {
  return here?.has(localBaseName(path)) ?? false;
}
