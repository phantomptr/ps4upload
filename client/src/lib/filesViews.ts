/**
 * The views Files opens over its listing, by address: finding files by name, what takes the
 * space, and the snapshots kept on the PS4. The old /search and /disk-usage, and /backup, open
 * them (App.tsx).
 *
 *   /files?view=search
 *   /files?view=space
 *   /files?view=snapshots
 */
export type FilesView = "search" | "space" | "snapshots";

const VIEWS: readonly FilesView[] = ["search", "space", "snapshots"];

/** The view a `?view=` asks for; null: the listing. */
export function parseFilesView(v: string | null): FilesView | null {
  return VIEWS.find((x) => x === v) ?? null;
}

/** Where this device keeps the folder Files was left in on a PS4. */
export const filesPathKey = (addr: string) => `ps4upload.files.path.${addr}`;

/** A link that opens Files on a view. */
export function filesViewLink(view: FilesView): string {
  return `/files?view=${view}`;
}
