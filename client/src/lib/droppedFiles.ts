/**
 * Files and folders dropped on the page in a browser, in groups the engine takes one after another
 * (lib/browserUpload stageFiles): the loose files together, then each folder by itself, its files
 * with their place in it.
 */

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

async function walk(e: FileSystemEntry, into: File[]): Promise<void> {
  if (e.isDirectory) {
    for (const c of await childrenOf(e as FileSystemDirectoryEntry)) await walk(c, into);
    return;
  }
  const f = await fileOf(e as FileSystemFileEntry);
  // Where a folder picker says it: relPathOf reads it there.
  Object.defineProperty(f, "webkitRelativePath", { value: e.fullPath.replace(/^\/+/, "") });
  into.push(f);
}

export async function groupDropped(entries: readonly (FileSystemEntry | File)[]): Promise<File[][]> {
  const loose: File[] = [];
  const folders: File[][] = [];
  for (const e of entries) {
    if (e instanceof File) loose.push(e);
    else if (e.isDirectory) {
      const files: File[] = [];
      await walk(e, files);
      folders.push(files);
    } else loose.push(await fileOf(e as FileSystemFileEntry));
  }
  return [loose, ...folders].filter((g) => g.length > 0);
}
