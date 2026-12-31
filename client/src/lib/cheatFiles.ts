import type { Cheat } from "../api/cheatsLive";

export interface CheatGroup {
  /** null: cheats of no listed file (or no files were given): shown without a name. */
  file: string | null;
  /** With each cheat's place in the whole list. */
  cheats: { cheat: Cheat; at: number }[];
}

/** A game's cheats under the files they come from, in the order of `files`. A file without any is
 *  there too: it can be removed. Without `files`, one plain list. */
export function groupCheats(cheats: readonly Cheat[], files: readonly string[] = []): CheatGroup[] {
  const all = cheats.map((cheat, at) => ({ cheat, at }));
  const groups: CheatGroup[] = files.map((file) => ({ file, cheats: all.filter((c) => c.cheat.file === file) }));
  const rest = all.filter((c) => !files.includes(c.cheat.file));
  if (rest.length > 0) groups.push({ file: null, cheats: rest });
  return groups;
}
