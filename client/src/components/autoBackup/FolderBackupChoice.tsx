// "Also back up these folders on the PS4": folders a homebrew app or an emulator keeps its saves
// in, zipped with every automatic backup, kept like the saves, and put back from here.

import { useState, type FormEvent } from "react";
import { FolderPlus, History, X } from "lucide-react";

import {
  checkBackupFolder,
  listFolderBackups,
  restoreFolderBackup,
  type FolderBackup,
  type FolderBackupFrom,
} from "../../api/engine";
import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { formatDate } from "../../lib/formatDate";
import { useTr } from "../../state/lang";
import { Button } from "../Button";
import { useConfirm } from "../ConfirmDialog";

/** Whether the engine can back up console folders: an older one leaves `folders` out. */
export function foldersSupported(settings: { folders?: string[] } | null | undefined): boolean {
  return Array.isArray(settings?.folders);
}

/** A folder list with `path` added once (as the engine keeps it: no trailing slash). */
export function withFolder(list: readonly string[], path: string): string[] {
  const p = path.length > 1 ? path.replace(/\/+$/, "") : path;
  return list.some((x) => x.toLowerCase() === p.toLowerCase()) ? [...list] : [...list, p];
}

/** "2026-11-20_031200" → a Date (UTC, as the engine names folder backups); null when it isn't one. */
export function stampDate(stamp: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})_(\d{2})(\d{2})(\d{2})/.exec(stamp);
  if (!m) return null;
  return new Date(Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6]));
}

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

export function FolderBackupChoice({
  addr,
  folders,
  onChange,
  driveCopies,
  disabled,
}: {
  addr: string;
  folders: string[];
  onChange: (folders: string[]) => void;
  /** Copies are kept on a PS4 drive too: listed as well. */
  driveCopies: boolean;
  disabled?: boolean;
}) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [lists, setLists] = useState<Array<{ from: FolderBackupFrom; path: string; backups: FolderBackup[] }> | null>(null);
  const [busy, setBusy] = useState(false);

  async function add(e: FormEvent) {
    e.preventDefault();
    const path = draft.trim();
    if (!path) return;
    setError(null);
    try {
      const ok = await checkBackupFolder(path);
      if (!ok.ok) {
        setError(ok.error ?? tr("saves_folders_refused", undefined, "This folder can't be backed up."));
        return;
      }
      onChange(withFolder(folders, ok.path ?? path));
      setDraft("");
    } catch (err) {
      setError(errorText(tr, err));
    }
  }

  async function load() {
    setBusy(true);
    setError(null);
    try {
      const out: Array<{ from: FolderBackupFrom; path: string; backups: FolderBackup[] }> = [];
      for (const f of await listFolderBackups(addr, "local")) out.push({ from: "local", ...f });
      if (driveCopies) {
        for (const f of await listFolderBackups(addr, "drive", { quiet: true }).catch(() => [])) out.push({ from: "drive", ...f });
      }
      setLists(out);
    } catch (err) {
      setError(errorText(tr, err));
    } finally {
      setBusy(false);
    }
  }

  async function restore(from: FolderBackupFrom, path: string, b: FolderBackup) {
    const ok = await confirm({
      title: tr("saves_folders_restore_title", undefined, "Put this folder backup back?"),
      body: tr(
        "saves_folders_restore_body_ps4",
        { path },
        "The backup's files are written back into {path} on the PS4, over the ones there. Close the app that uses it first. What the folder holds now is kept first, as a backup beside this one.",
      ),
      confirmLabel: tr("saves_folders_restore", undefined, "Restore"),
    });
    if (!ok) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await restoreFolderBackup({ addr, from, path, file: b.file });
      setNote(tr("saves_folders_restored", { path }, "{path} was put back."));
      await load();
    } catch (err) {
      setError(errorText(tr, err));
    } finally {
      setBusy(false);
    }
  }

  const placeName = (f: FolderBackupFrom) =>
    f === "drive" ? tr("backup_place_drive_ps4", undefined, "PS4 drive") : tr("backup_place_local", undefined, "This computer");

  return (
    <div className="flex flex-col gap-1 border-t border-[var(--color-border)] pt-3" data-testid="auto-backup-folders">
      <span className="font-medium">{tr("saves_folders_title_ps4", undefined, "Also back up these folders on the PS4")}</span>
      <p className="text-xs text-[var(--color-muted)]">
        {tr(
          "saves_folders_note_ps4",
          undefined,
          "For saves a homebrew app or an emulator keeps in a folder of its own, under /data, a USB drive or extended storage. Each folder that changed is zipped with every backup, keeps the same number of versions, and goes in Folders. Restore puts it back where it came from.",
        )}
      </p>
      <form onSubmit={(e) => void add(e)} className="flex flex-wrap items-center gap-2">
        <input
          className={`${fieldClass} min-w-0 flex-1`}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="/data/retroarch/saves"
          aria-label={tr("saves_folders_pick_ps4", undefined, "Folder on the PS4 to back up")}
          dir="ltr"
          spellCheck={false}
          disabled={disabled}
          data-testid="auto-backup-folders-path"
        />
        <Button type="submit" size="sm" leftIcon={<FolderPlus size={12} aria-hidden />} disabled={disabled || !draft.trim()} data-testid="auto-backup-folders-add">
          {tr("saves_folders_add", undefined, "Add folder")}
        </Button>
      </form>
      {folders.length > 0 && (
        <ul className="mt-1 flex flex-col gap-1" data-testid="auto-backup-folders-list">
          {folders.map((f) => (
            <li key={f} className="flex items-center gap-2">
              <span className="min-w-0 flex-1 break-all font-mono text-xs" dir="ltr">
                {f}
              </span>
              <Button
                variant="ghost"
                size="sm"
                leftIcon={<X size={12} aria-hidden />}
                aria-label={tr("saves_folders_remove", { path: f }, "Stop backing up {path}")}
                disabled={disabled}
                onClick={() => onChange(folders.filter((x) => x !== f))}
              />
            </li>
          ))}
        </ul>
      )}
      {folders.length > 0 && (
        <details
          className="mt-1 text-xs"
          onToggle={(e) => {
            if ((e.target as HTMLDetailsElement).open && lists === null) void load();
          }}
        >
          <summary className="cursor-pointer text-[var(--color-muted)]">
            <History size={12} className="me-1 inline" aria-hidden />
            {tr("saves_folders_backups", undefined, "Folder backups")}
          </summary>
          {busy && lists === null && <p className="mt-1 text-[var(--color-muted)]">{tr("loading")}</p>}
          {lists?.map((l) => (
            <div key={`${l.from}|${l.path}`} className="mt-2">
              <div className="break-all font-mono" dir="ltr">
                {l.path} <span className="text-[var(--color-muted)]">· {placeName(l.from)}</span>
              </div>
              {l.backups.length === 0 ? (
                <p className="text-[var(--color-muted)]">{tr("saves_folders_none", undefined, "No backup of this folder yet.")}</p>
              ) : (
                <ul className="mt-1 flex flex-col gap-0.5">
                  {l.backups.map((b) => {
                    const when = stampDate(b.stamp);
                    return (
                      <li key={b.file} className="flex flex-wrap items-center gap-2">
                        <span className="flex-1">
                          {when ? formatDate(when) : b.stamp} · {formatBytes(b.size)}
                          {b.tag === "beforerestore"
                            ? ` · ${tr("saves_folders_before_restore", undefined, "kept before a restore")}`
                            : ""}
                        </span>
                        <Button variant="ghost" size="sm" onClick={() => void restore(l.from, l.path, b)} disabled={busy || disabled}>
                          {tr("saves_folders_restore", undefined, "Restore")}
                        </Button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          ))}
        </details>
      )}
      {note && <p className="text-xs text-[var(--color-good)]">{note}</p>}
      {error && <p className="break-words text-xs text-[var(--color-bad)]">{error}</p>}
      {dialog}
    </div>
  );
}
