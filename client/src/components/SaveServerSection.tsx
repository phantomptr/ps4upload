// Automatic save backups also sent to a network server: one of the saved servers (Sources),
// a folder on it, and a Test that writes a small file there. Not tried on a PS4 yet.

import { useEffect, useState, type FormEvent } from "react";
import { Server } from "lucide-react";
import { listSources, testSaveServer, type SaveServer, type Source } from "../api/engine";
import { takesFiles } from "../lib/cloudDrives";
import { errorText } from "../lib/errorText";
import { useOnChange } from "../lib/useOnChange";
import { useTr } from "../state/lang";
import { Button } from "./Button";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

export function SaveServerSection({
  server,
  busy,
  onChange,
}: {
  server: SaveServer | null;
  busy: boolean;
  onChange: (s: SaveServer | null) => void;
}) {
  const tr = useTr();
  const [sources, setSources] = useState<Source[] | null>(null);
  const [source, setSource] = useState(server?.source ?? "");
  const [folder, setFolder] = useState(server?.folder ?? "");
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [testing, setTesting] = useState(false);

  useEffect(() => {
    listSources({ quiet: true })
      .then(setSources)
      .catch(() => setSources([]));
  }, []);
  useOnChange(`${server?.source ?? ""}\n${server?.folder ?? ""}`, () => {
    setSource(server?.source ?? "");
    setFolder(server?.folder ?? "");
  });

  const writable = (sources ?? []).filter(takesFiles);
  const save = (e: FormEvent) => {
    e.preventDefault();
    setNote(null);
    onChange(source ? { source, folder: folder.trim() } : null);
  };
  const test = async () => {
    if (!source) return;
    setTesting(true);
    setNote(null);
    try {
      await testSaveServer({ source, folder: folder.trim() });
      setNote({ ok: true, text: tr("auto_backup_server_test_ok") });
    } catch (e) {
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setTesting(false);
    }
  };
  const changed = source !== (server?.source ?? "") || folder.trim() !== (server?.folder ?? "");

  return (
    <form onSubmit={save} className="flex flex-col gap-1" data-testid="save-server">
      <span className="flex items-center gap-1.5 text-[var(--color-muted)]">
        <Server className="h-3.5 w-3.5" aria-hidden />
        {tr("auto_backup_server")}
      </span>
      <span className="text-xs text-[var(--color-muted)]">{tr("auto_backup_server_hint")}</span>
      {sources !== null && writable.length === 0 ? (
        <p className="text-xs">{tr("auto_backup_server_none")}</p>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <select
            className={fieldClass}
            value={source}
            disabled={busy}
            onChange={(e) => setSource(e.target.value)}
            aria-label={tr("auto_backup_server")}
            data-testid="save-server-source"
          >
            <option value="">{tr("auto_backup_server_off")}</option>
            {writable.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
          {source && (
            <input
              className={`${fieldClass} min-w-0 flex-1`}
              value={folder}
              onChange={(e) => setFolder(e.target.value)}
              placeholder={tr("auto_backup_server_folder")}
              aria-label={tr("auto_backup_server_folder")}
              dir="ltr"
              spellCheck={false}
            />
          )}
          {source && (
            <Button type="button" onClick={() => void test()} loading={testing} disabled={busy || testing}>
              {tr("auto_backup_server_test")}
            </Button>
          )}
          <Button type="submit" disabled={busy || !changed}>
            {tr("auto_backup_use_folder")}
          </Button>
        </div>
      )}
      {note && (
        <p role={note.ok ? "status" : "alert"} className={`text-xs ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
          {note.text}
        </p>
      )}
    </form>
  );
}
