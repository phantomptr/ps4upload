/**
 * The package files the PS4 keeps of an installed game (the game, its update, its add-ons), to
 * save on this computer. A package from the store stays locked to the PS4 that downloaded it.
 */
import { useEffect, useState } from "react";
import { HardDriveDownload } from "lucide-react";
import { downloadUrl, listDir } from "../../api/engine";
import { Button, Dialog, ErrorCard, Spinner } from "../../components";
import { logAction } from "../../lib/appLog";
import { downloadToPath, isDesktopApp, pickSavePath } from "../../lib/desktop";
import { withDetails } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { installedFolders, savedName, type InstalledFile } from "../../lib/installedFiles";
import { join } from "../../lib/ps4Path";
import { useSystemRead } from "../../lib/useSystemRead";
import { errorWords, setStopper, useActivity } from "../../state/activity";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";

async function find(addr: string, titleId: string): Promise<InstalledFile[]> {
  const out: InstalledFile[] = [];
  let answered = false;
  let last: unknown = null;
  const packages = async (dir: string, what: InstalledFile["what"], deeper: boolean): Promise<void> => {
    let entries;
    try {
      entries = (await listDir(addr, dir, 0, 200, { quiet: true })).entries;
      answered = true;
    } catch (e) {
      last = e;
      return;
    }
    for (const e of entries) {
      if (e.kind === "dir" && deeper) await packages(join(dir, e.name), what, false);
      else if (e.kind === "file" && e.name.toLowerCase().endsWith(".pkg")) out.push({ path: join(dir, e.name), size: e.size, what });
    }
  };
  for (const f of installedFolders(titleId)) await packages(f.dir, f.what, f.what === "addon");
  if (!answered && last) throw last;
  return out;
}

const WHAT: Record<InstalledFile["what"], string> = { game: "install_kind_game", update: "install_kind_update", addon: "install_kind_addon" };

export function InstalledFiles({ addr, titleId, name, onClose }: { addr: string; titleId: string; name: string; onClose: () => void }) {
  const tr = useTr();
  const [files, setFiles] = useState<InstalledFile[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    let gone = false;
    find(addr, titleId).then(
      (f) => !gone && setFiles(f),
      (e: unknown) => !gone && setError(e),
    );
    return () => {
      gone = true;
    };
  }, [addr, titleId]);

  const systemRead = useSystemRead();
  const save = async (f: InstalledFile) => {
    // A game's own files are outside the folders the helper reads for anyone: every one of these
    // was refused until a switch in Settings was found.
    if (!(await systemRead.ok(f.path))) return;
    const as = savedName(titleId, f);
    const url = downloadUrl(addr, f.path);
    logAction(`game: save ${f.path}`);
    if (!isDesktopApp()) {
      const a = document.createElement("a");
      a.href = url;
      a.download = as;
      a.click();
      return;
    }
    let dest: string | null;
    try {
      dest = await pickSavePath(as, tr("download_save_as"));
    } catch (e) {
      pushNotice("critical", withDetails(tr, "dialog_failed", e));
      return;
    }
    if (!dest) return;
    const { start, update, finish } = useActivity.getState();
    const act = start("download", `${name} (${tr(WHAT[f.what])})`, { addr, detail: dest, totalBytes: f.size });
    const abort = new AbortController();
    setStopper(act, () => abort.abort());
    onClose();
    let told = 0;
    try {
      const bytes = await downloadToPath(
        url,
        dest,
        (done, total) => {
          if (Date.now() - told < 1000) return;
          told = Date.now();
          update(act, { bytes: done, totalBytes: total || f.size });
        },
        abort.signal,
      );
      finish(act, "done", { bytes, totalBytes: bytes });
    } catch (e) {
      finish(act, abort.signal.aborted ? "stopped" : "failed", abort.signal.aborted ? {} : { error: errorWords(e) });
    }
  };

  return (
    <Dialog title={`${tr("game_files_button")}: ${name}`} onClose={onClose} wide>
      {systemRead.dialog}
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("game_files_hint")}</p>
      {error !== null ? (
        <ErrorCard error={error} />
      ) : files === null ? (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Spinner size={14} />
          {tr("loading")}
        </p>
      ) : files.length === 0 ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("library_empty")}</p>
      ) : (
        <ul className="flex flex-col gap-2" data-testid="installed-files">
          {files.map((f) => (
            <li key={f.path} className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2 text-sm">
              <span className="min-w-0 flex-1 basis-[12rem]">
                <span className="block">
                  {tr(WHAT[f.what])} · <span dir="ltr">{formatBytes(f.size)}</span>
                </span>
                <span className="block truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={f.path}>
                  {f.path}
                </span>
              </span>
              <Button size="sm" leftIcon={<HardDriveDownload size={13} aria-hidden />} onClick={() => void save(f)} aria-label={`${tr("download")}: ${f.path}`}>
                {tr("download")}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}
