/** The command palette's list (components/CommandPalette.tsx): the pure parts. */

export type CommandGroup = "screens" | "actions" | "ps4s" | "pins" | "play";

export interface PaletteCommand {
  id: string;
  label: string;
  /** More words it is found by. */
  keywords?: string[];
  /** A second, quieter part of the row (an address). */
  hint?: string;
  group: CommandGroup;
  /** Listed only once something is typed (the pin commands would crowd the list). */
  searchOnly?: boolean;
  run: () => void | Promise<void>;
}

/** Every word typed must be in the label, a keyword or the hint (any case). */
export function filterCommands(commands: readonly PaletteCommand[], query: string): PaletteCommand[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return commands.filter((c) => !c.searchOnly);
  return commands.filter((c) => {
    const text = [c.label, c.hint ?? "", ...(c.keywords ?? [])].join(" ").toLowerCase();
    return words.every((w) => text.includes(w));
  });
}

/** Runs of one group, in list order (a group shows once, where its first command is). */
export function groupCommands(commands: readonly PaletteCommand[]): { group: CommandGroup; items: PaletteCommand[] }[] {
  const out: { group: CommandGroup; items: PaletteCommand[] }[] = [];
  for (const c of commands) {
    const g = out.find((x) => x.group === c.group);
    if (g) g.items.push(c);
    else out.push({ group: c.group, items: [c] });
  }
  return out;
}
