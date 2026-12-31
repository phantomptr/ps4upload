// Where one installed game is stored on the PS4: its package, its update and its add-ons, each with
// its drive and path. Only what the PS4's own folders show: a place that was not found is never
// guessed from what its list of games says.

import { EngineError, type FsEntry } from "../../api/engine";
import { driveLabel } from "../../components/DriveSpace";
import type { DriveRow } from "../../lib/drives";
import { installedFolders, type InstalledFile } from "../../lib/installedFiles";
import { join } from "../../lib/ps4Path";
import type { Translator } from "../../state/lang";

export interface StoredPlace {
  what: InstalledFile["what"];
  /** The package file; for add-ons, the folder that holds them all. */
  path: string;
  /** The folder to open in Files. */
  folder: string;
}

const EXTENDED = /^\/mnt\/ext\d(?=\/|$)/;

/** The drives to look on: the PS4's own storage and the extended storage it has now (`drives`).
 *  Both places for extended storage when the drives are not known, or when the PS4 says the game is
 *  on extended storage and lists none. */
export function drivesToAsk(drives: readonly DriveRow[] | null, extended: boolean): string[] {
  const has = (drives ?? []).filter((d) => d.kind === "extended").map((d) => d.path);
  return ["", ...(has.length > 0 || (drives && !extended) ? has : ["/mnt/ext0", "/mnt/ext1"])];
}

/** The game's places on those drives. `list` reads a folder of the PS4; one that is not there is
 *  no place. Any other failure ends the look with what it had found. */
export async function findPlaces(
  list: (dir: string) => Promise<Pick<FsEntry, "name" | "kind" | "size">[]>,
  titleId: string,
  on: readonly string[],
  /** The PS4 lists add-ons of the game: only then are they looked for. */
  addOns: boolean,
): Promise<StoredPlace[]> {
  const out: StoredPlace[] = [];
  const folders = installedFolders(titleId).filter((f) => on.includes(EXTENDED.exec(f.dir)?.[0] ?? "") && (addOns || f.what !== "addon"));
  for (const what of ["game", "update", "addon"] as const) {
    for (const { dir } of folders.filter((f) => f.what === what)) {
      let entries;
      try {
        entries = await list(dir);
      } catch (e) {
        if (e instanceof EngineError && e.kind === "http" && e.status !== undefined && e.status < 500) continue;
        return out;
      }
      if (what === "addon") {
        if (entries.some((e) => e.kind === "dir")) out.push({ what, path: dir, folder: dir });
        continue;
      }
      for (const e of entries) {
        if (e.kind === "file" && e.size > 0 && /\.pkg$/i.test(e.name)) out.push({ what, path: join(dir, e.name), folder: dir });
      }
    }
  }
  return out;
}

/** "Internal storage", "Extended storage 1", or the name the person gave the drive. */
export function driveWords(tr: Translator, path: string, drives: readonly DriveRow[] | null): string {
  const root = EXTENDED.exec(path)?.[0];
  if (!root) return tr("storage_internal");
  const row = drives?.find((d) => d.path === root);
  return row ? driveLabel(tr, row) : tr("storage_extended", { n: String(Number(root.slice(-1)) + 1) });
}
