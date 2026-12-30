/**
 * Files and folders dropped on the page in a browser, in groups the engine takes one after another
 * (lib/browserUpload stageGroups): the loose files together, then each folder by itself, its files
 * with their place in it.
 */
import { SendCancelled } from "./browserUpload";

/** What was dropped. Read while the drop event lasts: its items are gone after it. */
export function droppedEntries(data: DataTransfer): (FileSystemEntry | File)[] {
  return Array.from(data.items)
    .filter((i) => i.kind === "file")
    .flatMap((i) => i.webkitGetAsEntry?.() ?? i.getAsFile() ?? []);
}

const fileOf = (e: FileSystemFileEntry) => new Promise<File>((ok, bad) => e.file(ok, bad));

/** A folder's entries: the browser hands them out in pieces, an empty one last. */
async function childrenOf(e: FileSystemDirectoryEntry): Promise<FileSystemEntry[]> {
  const reader = e.createReader();
  const all: FileSystemEntry[] = [];
  for (;;) {
    const some = await new Promise<FileSystemEntry[]>((ok, bad) => reader.readEntries(ok, bad));
    if (some.length === 0) return all;
    all.push(...some);
  }
}

/** Every file under the folder `e`, into `into`; how many folders there held nothing. */
async function walk(e: FileSystemDirectoryEntry, into: File[], signal?: AbortSignal): Promise<number> {
  const children = await childrenOf(e);
  if (children.length === 0) return 1;
  let empty = 0;
  for (const c of children) {
    if (signal?.aborted) throw new SendCancelled("cancelled");
    if (c.isDirectory) {
      empty += await walk(c as FileSystemDirectoryEntry, into, signal);
      continue;
    }
    const f = await fileOf(c as FileSystemFileEntry);
    // Where a folder picker says it: relPathOf reads it there.
    Object.defineProperty(f, "webkitRelativePath", { value: c.fullPath.replace(/^\/+/, "") });
    into.push(f);
  }
  return empty;
}

export interface Picked {
  groups: File[][];
  /** Folders with nothing in them, there or further in: a browser sends files, so these stay
   *  behind. */
  emptyFolders: number;
}

export async function groupDropped(entries: readonly (FileSystemEntry | File)[], signal?: AbortSignal): Promise<Picked> {
  const loose: File[] = [];
  const folders: File[][] = [];
  let emptyFolders = 0;
  for (const e of entries) {
    if (e instanceof File) loose.push(e);
    else if (e.isDirectory) {
      const files: File[] = [];
      emptyFolders += await walk(e as FileSystemDirectoryEntry, files, signal);
      folders.push(files);
    } else loose.push(await fileOf(e as FileSystemFileEntry));
  }
  return { groups: [loose, ...folders].filter((g) => g.length > 0), emptyFolders };
}

/** Whether this browser can pick a whole folder. The field's attribute alone does not tell: phones
 *  had it for years while their picker only took files. Chrome on Android takes folders since 132,
 *  iPhone and iPad since 18.4. */
export function canPickFolder(
  nav: { userAgent: string; maxTouchPoints?: number } = navigator,
  hasAttribute = typeof document !== "undefined" && "webkitdirectory" in document.createElement("input"),
): boolean {
  if (!hasAttribute) return false;
  const ua = nav.userAgent;
  const atLeast = (m: RegExpExecArray | null, major: number, minor = 0) =>
    !!m && (Number(m[1]) > major || (Number(m[1]) === major && Number(m[2] ?? 0) >= minor));
  if (/android/i.test(ua)) return !/; wv\)/.test(ua) && atLeast(/Chrome\/(\d+)/.exec(ua), 132);
  if (/iPhone|iPad|iPod/.test(ua)) return atLeast(/OS (\d+)_(\d+)/.exec(ua), 18, 4);
  // An iPad asking for desktop pages says it is a Mac.
  if (/Macintosh/.test(ua) && (nav.maxTouchPoints ?? 0) > 1) return atLeast(/Version\/(\d+)\.(\d+)/.exec(ua), 18, 4);
  return true;
}
