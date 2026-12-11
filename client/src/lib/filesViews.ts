/**
 * The views Files opens over its listing, by address: finding files by name and what takes the
 * space. The old /search and /disk-usage open them (App.tsx).
 *
 *   /files?view=search
 *   /files?view=space
 */
export type FilesView = "search" | "space";

const VIEWS: readonly FilesView[] = ["search", "space"];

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
