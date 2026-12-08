/**
 * Renaming package files: the patterns offered, what each state is called, and what a click on
 * Rename sends. Pure; lib/pkgRename.test.ts covers it.
 */
import type { RenameItem, RenameState } from "../api/engine";

/** The patterns offered, the first the default. The engine fills the words in braces. */
export const RENAME_PATTERNS: readonly string[] = [
  "{title} [{title_id}] [v{version}] [{kind}]",
  "{title_id} - {title} - v{version} - {kind}",
  "{title} ({title_id}) v{version}",
  "{content_id} [v{version}] [{kind}]",
];

/** The words a pattern may use. */
export const RENAME_TOKENS: readonly string[] = [
  "title",
  "title_id",
  "content_id",
  "version",
  "pkg_version",
  "kind",
];

/** The i18n key of an item's state. */
export function renameStateKey(state: RenameState): string {
  return `rename_state_${state}`;
}

/** The state is one to point out (something keeps the package from its new name). */
export function renameStateWarns(state: RenameState): boolean {
  return (
    state === "exists" ||
    state === "duplicate" ||
    state === "in_use" ||
    state === "unreadable" ||
    state === "failed" ||
    state === "not_allowed"
  );
}

/** The packages a click on Rename sends: the ones the preview says it would rename, minus the
 *  ones the person unticked. */
export function toRename(items: RenameItem[], skipped: ReadonlySet<string>): string[] {
  return items.filter((i) => i.state === "rename" && !skipped.has(i.path)).map((i) => i.path);
}

/** Counts by outcome, for the line under the list. */
export function renameCounts(items: RenameItem[]): { rename: number; renamed: number; same: number; blocked: number } {
  let rename = 0;
  let renamed = 0;
  let same = 0;
  let blocked = 0;
  for (const i of items) {
    if (i.state === "rename") rename++;
    else if (i.state === "renamed") renamed++;
    else if (i.state === "same") same++;
    else blocked++;
  }
  return { rename, renamed, same, blocked };
}

/** A typed pattern's first problem as an i18n key, or null when the engine can be asked: it must
 *  name the package by its title, title ID or content ID, and use only known words. */
export function patternProblem(pattern: string): string | null {
  if (!pattern.trim()) return "rename_pattern_empty";
  const words = [...pattern.matchAll(/\{([^{}]*)\}/g)].map((m) => m[1]);
  const stripped = pattern.replace(/\{[^{}]*\}/g, "");
  if (stripped.includes("{") || stripped.includes("}")) return "rename_pattern_braces";
  if (words.some((w) => !RENAME_TOKENS.includes(w))) return "rename_pattern_unknown";
  if (!words.some((w) => w === "title" || w === "title_id" || w === "content_id")) return "rename_pattern_needs_name";
  return null;
}
