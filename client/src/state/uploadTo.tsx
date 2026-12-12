import { createTransfer, type FsEntry } from "../api/engine";
import type { ConfirmOptions, ConfirmResult } from "../components/ConfirmDialog";
import { FolderDiffNote } from "../components/FolderDiffNote";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { namesIn } from "../lib/folderNames";
import { releaseAfterTransfer, releaseCopy } from "../lib/pickedFiles";
import { join, localBaseName } from "../lib/ps4Path";
import { errorWords, followTransfers, useActivity } from "./activity";
import type { Translator } from "./lang";
import { useUploadSettings } from "./uploadSettings";

/** How starting an upload went, in words. */
export interface UploadSaid {
  tone: "good" | "bad";
  text: string;
  /** Some uploads did start: they can be followed. */
  toTransfers?: boolean;
  /** How many were added. */
  added?: number;
}

/**
 * Uploads files and folders of this computer into a folder on the PS4, from Files or from
 * Upload & Install. Names already there are asked about first: replace them, put them in another
 * folder (with `ask` and `elsewhere`), or leave them out. Settings › Uploads › "Always
 * overwrite without asking" replaces them unasked. Null when there was nothing to do, or
 * everything was left out.
 */
export async function uploadTo({
  addr,
  dest,
  sources: all,
  here: known,
  confirm,
  ask,
  elsewhere,
  tr,
}: {
  addr: string;
  dest: string;
  sources: string[];
  /** What is in the folder already, when the caller has read all of it. */
  here?: ReadonlyMap<string, FsEntry["kind"]>;
  confirm: (opts: ConfirmOptions) => Promise<boolean>;
  /** Asks Replace, Another folder or Leave these out (useConfirm's `ask`); without it, Replace or
   *  Leave these out. */
  ask?: (opts: ConfirmOptions) => Promise<ConfirmResult>;
  /** Picks the other folder (components/UploadElsewhereDialog). */
  elsewhere?: (addr: string, dest: string, name: string) => Promise<string | null>;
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
  const clashes = useUploadSettings.getState().alwaysOverwrite
    ? []
    : all.filter((src) => here.has(localBaseName(src)));
  let sources = all;
  let moved: UploadSaid | null = null;
  if (clashes.length > 0) {
    const question: ConfirmOptions = {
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
      // Replacing overwrites what is on the PS4: the red button, and Enter lands on Skip.
      danger: true,
    };
    const labels = { confirmLabel: tr("upload_replace"), cancelLabel: tr("upload_skip_these") };
    let answer: "replace" | "elsewhere" | "skip";
    if (ask && elsewhere) {
      const r = await ask({ ...question, ...labels, otherLabel: tr("upload_elsewhere_choice") });
      answer = r.confirmed ? "replace" : r.choice === "other" ? "elsewhere" : "skip";
    } else {
      answer = (await confirm({ ...question, ...labels })) ? "replace" : "skip";
    }
    if (answer !== "replace") {
      sources = all.filter((src) => !clashes.includes(src));
      const folder =
        answer === "elsewhere" && elsewhere ? await elsewhere(addr, dest, localBaseName(clashes[0])) : null;
      if (folder) {
        // The other folder may have them too: asked again there.
        moved = await uploadTo({ addr, dest: folder, sources: clashes, confirm, ask, elsewhere, tr });
      } else {
        for (const src of clashes) releaseCopy(src);
      }
    }
    if (sources.length === 0) return moved;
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
  // The ones put in another folder: their trouble is said, else all of them count.
  if (moved?.tone === "bad") return { ...moved, toTransfers: true };
  const count = added + (moved?.added ?? 0);
  return { tone: "good", text: tr("upload_added", { count }), toTransfers: true, added: count };
}
