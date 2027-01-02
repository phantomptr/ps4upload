import { useCallback, useEffect, useState, type FormEvent } from "react";
import { FolderOpen, HardDriveDownload, Loader2 } from "lucide-react";
import {
  getAutoBackup,
  listUsers,
  runAutoBackup,
  setAutoBackup,
  type AutoBackupChange,
  type AutoBackupState,
} from "../api/engine";
import { AutoBackupConsoles } from "./autoBackup/AutoBackupConsoles";
import { BackupLayoutChoice, layoutSupported } from "./autoBackup/BackupLayoutChoice";
import { BackupProgressDialog, BackupRunBar, useBackupRuns } from "./autoBackup/BackupProgress";
import { ConsoleCopyChoice } from "./autoBackup/ConsoleCopyChoice";
import { FolderBackupChoice, foldersSupported } from "./autoBackup/FolderBackupChoice";
import { BrowseEngine } from "./BrowseEngine";
import { Button } from "./Button";
import { Card } from "./Card";
import { ErrorCard } from "./ErrorCard";
import { SaveServerSection } from "./SaveServerSection";
import { consoleOf, INTERVAL_CHOICES, intervalKey, isOnFor, KEEP_CHOICES, passWords } from "../lib/autoBackup";
import { canPickFolder, pickSaveFolder } from "../lib/desktop";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { errorText, plainText, withDetails } from "../lib/errorText";
import { logAction } from "../lib/appLog";
import { useOnChange } from "../lib/useOnChange";
import { useLangStore, useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const POLL_MS = 5000;
/** The PS4s the person said No to adding to the automatic backups (on this device). */
const DECLINED_KEY = "ps4upload.auto_backup.declined";

function readDeclined(): string[] {
  try {
    const v: unknown = JSON.parse(safeGetItem(DECLINED_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}
const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

function when(ms: number, lang: string): string {
  return formatDate(ms, "datetime", lang);
}

/** The engine's automatic save backups, for the selected PS4. */
export function AutoBackupCard({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [state, setState] = useState<AutoBackupState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** A change, a backup now or the folder window that did not work. Apart from `error`, which goes
   *  with the next look that works, a few seconds later. */
  const [actionError, setActionError] = useState<string | null>(null);
  const [dir, setDir] = useState("");
  const [declined, setDeclined] = useState(readDeclined);
  const [progressOpen, setProgressOpen] = useState(false);
  const [userNames, setUserNames] = useState<Map<number, string>>(new Map());

  const load = useCallback(async () => {
    try {
      const s = await getAutoBackup({ quiet: true });
      setState(s);
      setError(null);
    } catch (e) {
      setError(errorText(tr, e));
    }
  }, [tr]);

  useEffect(() => {
    let gone = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const loop = async () => {
      await load();
      if (!gone) timer = setTimeout(() => void loop(), POLL_MS);
    };
    void loop();
    return () => {
      gone = true;
      if (timer) clearTimeout(timer);
    };
  }, [load]);

  useOnChange(state?.settings.dir, () => setDir(state?.settings.dir ?? ""));
  const anyRunning = !!state?.consoles.some((c) => c.running);
  // The record of the runs: asked again whenever a pass starts or ends.
  const lastPass = state ? (consoleOf(state, addr)?.lastPassMs ?? 0) : 0;
  const runs = useBackupRuns(false, `${anyRunning}-${lastPass}`);
  useEffect(() => {
    if (!progressOpen) return;
    listUsers(addr, { quiet: true })
      .then((u) => setUserNames(new Map(u.map((x) => [x.userId >>> 0, x.name]))))
      .catch(() => undefined);
  }, [progressOpen, addr]);

  const change = async (c: AutoBackupChange, what: string) => {
    setBusy(true);
    setActionError(null);
    try {
      setState(await setAutoBackup(c));
      setError(null);
      logAction(`saves: automatic backups: ${what}`);
    } catch (e) {
      setActionError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  /** A PS4 turned on (its first backup starts when the backups are on) or off. */
  const choose = async (a: string, on: boolean) => {
    if (on) {
      await change({ addConsole: a }, "add console");
      if (state?.settings.enabled) await runAutoBackup(a).catch(() => undefined);
      const next = declined.filter((d) => d !== a);
      setDeclined(next);
      safeSetItem(DECLINED_KEY, JSON.stringify(next));
    } else {
      await change({ removeConsole: a }, "remove console");
      const next = declined.includes(a) ? declined : [...declined, a];
      setDeclined(next);
      safeSetItem(DECLINED_KEY, JSON.stringify(next));
    }
  };

  const runNow = async () => {
    setBusy(true);
    setActionError(null);
    try {
      await runAutoBackup(addr);
      logAction("saves: automatic backup now");
      await load();
    } catch (e) {
      setActionError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const chooseDir = async () => {
    setActionError(null);
    let picked: string | null;
    try {
      picked = await pickSaveFolder(tr("auto_backup_pick_folder"), state?.dir);
    } catch (e) {
      setActionError(withDetails(tr, "dialog_failed", e));
      return;
    }
    if (picked) await change({ dir: picked }, "folder");
  };

  const saveDir = (e: FormEvent) => {
    e.preventDefault();
    void change({ dir: dir.trim() }, "folder");
  };

  if (!state) {
    return (
      <Card title={tr("auto_backup_title")}>
        {error ? (
          <ErrorCard words={error} onRetry={() => void load()} />
        ) : (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
      </Card>
    );
  }

  const on = isOnFor(state, addr);
  const mine = consoleOf(state, addr);
  const s = state.settings;

  return (
    <Card title={tr("auto_backup_title")}>
      <div className="flex flex-col gap-3 text-sm">
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={on}
            disabled={busy}
            onChange={(e) =>
              void change(
                e.target.checked ? { enabled: true, addConsole: addr } : { removeConsole: addr },
                e.target.checked ? "on" : "off",
              )
            }
          />
          <span className="font-medium">{tr("auto_backup_on")}</span>
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("auto_backup_hint")}</p>

        <div className="flex flex-wrap items-end gap-3">
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("auto_backup_how_often")}</span>
            <select
              className={fieldClass}
              value={s.intervalMinutes}
              disabled={busy}
              onChange={(e) => void change({ intervalMinutes: Number(e.target.value) }, "interval")}
            >
              {[...new Set([...INTERVAL_CHOICES, s.intervalMinutes])].map((m) => (
                <option key={m} value={m}>
                  {tr(intervalKey(m), { n: m })}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("auto_backup_keep")}</span>
            <select
              className={fieldClass}
              value={s.keep}
              disabled={busy}
              onChange={(e) => void change({ keep: Number(e.target.value) }, "keep")}
            >
              {[...new Set([...KEEP_CHOICES, s.keep])].sort((a, b) => a - b).map((k) => (
                <option key={k} value={k}>
                  {tr("auto_backup_keep_n", { n: k })}
                </option>
              ))}
            </select>
          </label>
          <label className="flex items-center gap-2 pb-2">
            <input
              type="checkbox"
              checked={s.whenSeen}
              disabled={busy}
              onChange={(e) => void change({ whenSeen: e.target.checked }, "when seen")}
            />
            <span>{tr("auto_backup_when_seen")}</span>
          </label>
          {s.whenClosed !== undefined && (
            <label className="flex items-center gap-2 pb-2">
              <input
                type="checkbox"
                checked={s.whenClosed}
                disabled={busy}
                onChange={(e) => void change({ whenClosed: e.target.checked }, "when closed")}
                data-testid="auto-backup-when-closed"
              />
              <span>{tr("auto_backup_when_closed")}</span>
            </label>
          )}
          {s.notice !== undefined && (
            <label className="flex items-center gap-2 pb-2">
              <input
                type="checkbox"
                checked={s.notice}
                disabled={busy}
                onChange={(e) => void change({ notice: e.target.checked }, "notice")}
                data-testid="auto-backup-notice"
              />
              <span>{tr("auto_backup_notice")}</span>
            </label>
          )}
        </div>

        <form onSubmit={saveDir} className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("auto_backup_folder")}</span>
          <span className="text-xs text-[var(--color-muted)]">{tr("auto_backup_share_hint")}</span>
          <div className="flex flex-wrap items-center gap-2">
            <input
              className={`${fieldClass} min-w-0 flex-1`}
              value={dir}
              onChange={(e) => setDir(e.target.value)}
              placeholder={state.dir}
              aria-label={tr("auto_backup_folder")}
              dir="ltr"
              spellCheck={false}
            />
            {canPickFolder() ? (
              <Button type="button" onClick={() => void chooseDir()} disabled={busy}>
                <FolderOpen className="h-4 w-4" aria-hidden />
                {tr("auto_backup_choose")}
              </Button>
            ) : (
              <BrowseEngine kind="folder" disabled={busy} onPick={setDir} />
            )}
            <Button type="submit" disabled={busy || dir.trim() === s.dir}>
              {tr("auto_backup_use_folder")}
            </Button>
          </div>
          <p className="text-xs text-[var(--color-muted)]">{tr("auto_backup_folder_now", { folder: state.dir })}</p>
        </form>

        <SaveServerSection server={s.server} busy={busy} onChange={(server) => void change({ server }, "server")} />

        <AutoBackupConsoles settings={s} busy={busy} declined={declined} onChoose={(a, on) => void choose(a, on)} />
        {s.consoleDrive !== undefined && (
          <ConsoleCopyChoice
            addr={addr}
            drive={s.consoleDrive}
            status={state.consoleCopy}
            disabled={busy}
            onChange={(consoleDrive) => {
              if (consoleDrive !== s.consoleDrive) void change({ consoleDrive }, "PS4 drive copy");
            }}
          />
        )}
        {layoutSupported(s) && (
          <BackupLayoutChoice settings={s} disabled={busy} onChange={(patch) => void change(patch, "layout")} />
        )}
        {foldersSupported(s) && (
          <FolderBackupChoice
            addr={addr}
            folders={s.folders ?? []}
            driveCopies={!!s.consoleDrive}
            disabled={busy}
            onChange={(folders) => void change({ folders }, "folders")}
          />
        )}

        <div className="flex flex-wrap items-center gap-2">
          <Button onClick={() => void runNow()} disabled={busy || !!mine?.running}>
            {mine?.running ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <HardDriveDownload className="h-4 w-4" aria-hidden />
            )}
            {mine?.running ? tr("auto_backup_running") : tr("auto_backup_now")}
          </Button>
          {on && mine?.nextPassMs && (
            <span className="text-xs text-[var(--color-muted)]">
              {tr("auto_backup_next", { time: when(mine.nextPassMs, lang) })}
            </span>
          )}
        </div>

        {mine?.last && (
          <div role="status" className="flex flex-col gap-0.5">
            <p className="text-xs text-[var(--color-muted)]">
              {tr("auto_backup_last", { time: when(mine.last.atMs, lang) })}
            </p>
            {passWords(mine.last).map((w) => (
              <p
                key={w.key}
                className={mine.last?.error ? "text-[var(--color-bad)]" : undefined}
              >
                {plainText(tr, w)}
              </p>
            ))}
          </div>
        )}
        <BackupRunBar runs={runs} running={!!mine?.running} onOpen={() => setProgressOpen(true)} onStarted={() => void load()} />
        <p className="text-xs text-[var(--color-muted)]">{tr("auto_backup_same_ps4")}</p>
        {actionError && <ErrorCard words={actionError} onDismiss={() => setActionError(null)} />}
        {error && <ErrorCard words={error} onDismiss={() => setError(null)} />}
        {progressOpen && (
          <BackupProgressDialog onClose={() => setProgressOpen(false)} userName={(id) => userNames.get(id >>> 0)} />
        )}
      </div>
    </Card>
  );
}
