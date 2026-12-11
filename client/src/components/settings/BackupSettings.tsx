import { useRef, useState } from "react";
import { Download } from "lucide-react";
import { Button } from "../Button";
import { Dialog } from "../Dialog";
import { saveTextFile } from "../../lib/desktop";
import { errorText } from "../../lib/errorText";
import { safeGetItem, safeRemoveItem, safeSetItem } from "../../lib/safeStorage";
import { applyBackup, backupBeforeChange, backupFileName, makeBackup, readBackup, RESTORED_KEY } from "../../lib/settingsBackup";
import { logAction } from "../../lib/appLog";
import { useTr } from "../../state/lang";
import { useWorkRunning } from "../../state/workRunning";

import { SettingsBackups } from "./SettingsBackups";

type Note = { ok: boolean; text: string } | null;

/** Settings › Back up and restore settings: the settings and saved PS4s to a file and back. */
export function BackupSettings() {
  const tr = useTr();
  const [note, setNote] = useState<Note>(null);
  const [pending, setPending] = useState<{ items: Record<string, string>; reset: string[] } | null>(null);
  const working = useWorkRunning();
  const fileRef = useRef<HTMLInputElement>(null);

  const exportNow = async () => {
    setNote(null);
    const now = new Date();
    const text = JSON.stringify(makeBackup(safeGetItem, __APP_VERSION__, now), null, 2);
    try {
      const where = await saveTextFile(backupFileName(now), tr("backup_dialog_title"), text);
      if (where === null) return;
      logAction("settings backup saved");
      setNote({ ok: true, text: where ? tr("backup_saved", { path: where }) : tr("backup_saved_browser") });
    } catch (e) {
      setNote({ ok: false, text: tr("backup_save_failed", { error: errorText(tr, e) }) });
    }
  };

  const onFile = async (file: File | undefined) => {
    if (!file) return;
    setNote(null);
    try {
      const r = readBackup(await file.text());
      if (r.ok) setPending({ items: r.items, reset: r.reset });
      else setNote({ ok: false, text: tr(`backup_err_${r.reason}`) });
    } catch (e) {
      setNote({ ok: false, text: tr("backup_read_failed", { error: errorText(tr, e) }) });
    }
  };

  const restore = async () => {
    if (!pending) return;
    // A copy of how they were, to go back to (the list below); the restore goes on without one.
    await backupBeforeChange("before-restore").catch(() => undefined);
    applyBackup(pending, safeSetItem, safeRemoveItem);
    safeSetItem(RESTORED_KEY, "1");
    logAction("settings restored from a backup");
    setPending(null);
    setNote({ ok: true, text: tr("backup_restored") });
    // Every store reads its settings at start: a reload uses the restored ones everywhere.
    setTimeout(() => window.location.reload(), 1200);
  };

  return (
    <div>
      <p className="text-xs text-[var(--color-muted)]">{tr("backup_hint")}</p>
      <div className="mt-3 flex flex-wrap gap-2">
        <Button variant="primary" size="sm" onClick={() => void exportNow()} leftIcon={<Download size={12} aria-hidden />}>
          {tr("backup_export")}
        </Button>
        <Button size="sm" onClick={() => fileRef.current?.click()}>
          {tr("backup_import")}
        </Button>
        <input
          ref={fileRef}
          type="file"
          accept="application/json,.json"
          className="hidden"
          data-testid="backup-file"
          onChange={(e) => {
            void onFile(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      {note && (
        <p
          role={note.ok ? "status" : "alert"}
          className={note.ok ? "mt-2 text-sm text-[var(--color-good)]" : "mt-2 text-sm text-[var(--color-bad)]"}
        >
          {note.text}
        </p>
      )}
      <div className="mt-4 border-t border-[var(--color-border)] pt-3">
        <SettingsBackups />
      </div>
      {pending && (
        <Dialog title={tr("backup_restore_confirm_title")} onClose={() => setPending(null)}>
          <p className="text-sm text-[var(--color-muted)]">{tr("backup_restore_confirm")}</p>
          {/* The app reloads to use the restored settings. */}
          {working && <p className="mt-2 text-sm text-[var(--color-warn)]">{tr("topbar_reload_confirm_body")}</p>}
          <div className="mt-4 flex justify-end gap-2">
            <Button variant="ghost" onClick={() => setPending(null)}>
              {tr("cancel")}
            </Button>
            <Button variant="primary" onClick={() => void restore()}>
              {tr("backup_restore")}
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
