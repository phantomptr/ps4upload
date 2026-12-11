import { createTransfer, type FsEntry } from "../api/engine";
import type { ConfirmOptions } from "../components/ConfirmDialog";
import { FolderDiffNote } from "../components/FolderDiffNote";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { namesIn } from "../lib/folderNames";
import { releaseAfterTransfer, releaseCopy } from "../lib/pickedFiles";
import { join, localBaseName } from "../lib/ps4Path";
import { errorWords, followTransfers, useActivity } from "./activity";
import type { Translator } from "./lang";

/** How starting an upload went, in words. */
export interface UploadSaid {
  tone: "good" | "bad";
  text: string;
  /** Some uploads did start: they can be followed. */
  toTransfers?: boolean;
}

/**
 * Uploads files and folders of this computer into a folder on the PS4, from Files or from
 * Upload & Install. Names already there are asked about first: replace them, or leave them out.
 * Null when there was nothing to do, or everything was left out.
 */
export async function uploadTo({
  addr,
  dest,
  sources: all,
  here: known,
  confirm,
  tr,
}: {
  addr: string;
  dest: string;
  sources: string[];
  /** What is in the folder already, when the caller has read all of it. */
  here?: ReadonlyMap<string, FsEntry["kind"]>;
  confirm: (opts: ConfirmOptions) => Promise<boolean>;
  tr: Translator;
}): Promise<UploadSaid | null> {
  if (all.length === 0) return null;
  let here: ReadonlyMap<string, FsEntry["kind"]>;
  try {
    here = known ?? (await namesIn(addr, dest));
  } catch (e) {
    for (const src of all) releaseCopy(src);
    return { tone: "bad", text: errorText(tr, e) };
  }
  const clashes = all.filter((src) => here.has(localBaseName(src)));
  let sources = all;
  if (clashes.length > 0) {
    const replace = await confirm({
      title: tr("upload_replace_title", { count: clashes.length }),
      // A folder over a folder: what it would change, for the first few.
      body: (
        <div className="flex flex-col gap-2">
          <p>{tr("upload_replace_body")}</p>
          {clashes
            .filter((src) => here.get(localBaseName(src)) === "dir")
            .slice(0, 3)
            .map((src) => (
              <FolderDiffNote key={src} addr={addr} src={src} dest={join(dest, localBaseName(src))} />
            ))}
        </div>
      ),
      details: clashes.map(localBaseName),
      confirmLabel: tr("upload_replace"),
      cancelLabel: tr("upload_skip_these"),
      // Replacing overwrites what is on the PS4: the red button, and Enter lands on Skip.
      danger: true,
    });
    if (!replace) {
      sources = all.filter((src) => !clashes.includes(src));
      for (const src of clashes) releaseCopy(src);
    }
    if (sources.length === 0) return null;
  }
  let added = 0;
  let firstError: unknown = null;
  const { start, finish } = useActivity.getState();
  for (const src of sources) {
    try {
      const id = await createTransfer(addr, src, dest);
      // A file picked on a phone was copied into the app: the copy goes once this is over.
      releaseAfterTransfer(id, src);
      followTransfers(start("upload", localBaseName(src), { addr, detail: dest, transfers: [id] }), [id]);
      added++;
    } catch (e) {
      releaseCopy(src);
      finish(start("upload", localBaseName(src), { addr, detail: dest }), "failed", { error: errorWords(e) });
      firstError ??= e;
    }
  }
  logAction(`upload: ${added}/${sources.length} item(s) to ${dest}`);
  if (firstError) {
    return {
      tone: "bad",
      text: `${tr("upload_add_failed", { count: sources.length - added })} ${errorText(tr, firstError)}`,
      toTransfers: added > 0,
    };
  }
  return { tone: "good", text: tr("upload_added", { count: added }), toTransfers: true };
}
