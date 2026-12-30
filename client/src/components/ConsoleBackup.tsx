import { useEffect, useState } from "react";
import { DatabaseBackup, FolderOpen } from "lucide-react";
import { BrowseEngine } from "./BrowseEngine";
import { cancelConsoleBackup, listGames, startConsoleBackup, type ConsoleBackupStatus } from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { ProgressBar } from "./ProgressBar";
import { logAction } from "../lib/appLog";
import { canPickFolder, canShowInFolder, pickSaveFolder, showInFolder } from "../lib/desktop";
import { errorText } from "../lib/errorText";
import { safeGetItem, safeRemoveItem, safeSetItem } from "../lib/safeStorage";
import { formatBytes } from "../lib/format";
import { errorWords, followConsoleBackup, useActivity, useConsoleBackups } from "../state/activity";
import { useTr } from "../state/lang";

const STEPS = ["restore_step_1", "restore_step_2", "restore_step_3", "restore_step_4", "restore_step_5"];

/** The folder these backups go to; none: the app's own data folder. */
const FOLDER_KEY = "ps4upload.console_backup.folder";

/** How far a backup is, 0 to 100: its four steps, the saves by how many games are done. */
export function backupPercent(s: Pick<ConsoleBackupStatus, "step" | "gamesDone" | "games">): number {
  switch (s.step) {
    case "users":
      return 0;
    case "registry":
      return 5;
    case "saves":
      return 10 + (s.games > 0 ? Math.round((75 * Math.min(s.gamesDone, s.games)) / s.games) : 0);
    case "system":
      return 85;
    default:
      return 100;
  }
}

/** The games whose saves are not in the backup, by name (and ID: two editions can share a name). */
function SavesMissing({ addr, ids }: { addr: string; ids: string[] }) {
  const tr = useTr();
  const [names, setNames] = useState<Record<string, string>>({});
  useEffect(() => {
    let live = true;
    listGames(addr, false, { quiet: true })
      .then((l) => {
        if (live) setNames(Object.fromEntries(l.map((g) => [g.titleId, g.name])));
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [addr]);
  return (
    <div role="alert" className="text-[var(--color-bad)]" data-testid="cbackup-saves-missing">
      <p className="font-medium">{tr("cbackup_saves_missing")}</p>
      <ul className="list-disc ps-5">
        {ids.map((id) => (
          <li key={id} className="break-words">
            {names[id] && names[id] !== id ? `${names[id]} (${id})` : id}
          </li>
        ))}
      </ul>
      <p>{tr("cbackup_saves_missing_hint")}</p>
    </div>
  );
}

/** A copy of the PS4 on this computer before a reset, and the steps to put it back by hand. */
export function ConsoleBackup({ addr }: { addr: string }) {
  const tr = useTr();
  // Followed in state/activity.ts, whether this is on screen or not; one still going from before
  // the page was loaded again shows too.
  const [act, setAct] = useState<string | null>(
    () => useActivity.getState().entries.find((e) => e.outcome === "running" && e.backup && e.addr === addr)?.id ?? null,
  );
  const job = useConsoleBackups((s) => (act ? s.byAct[act] : undefined)) ?? null;
  const [error, setError] = useState<string | null>(null);
  const [folder, setFolder] = useState(() => safeGetItem(FOLDER_KEY) ?? "");
  /** The backup asked to stop, until it says it has. */
  const [stopping, setStopping] = useState<string | null>(null);

  const changeFolder = (path: string) => {
    setFolder(path);
    if (path) safeSetItem(FOLDER_KEY, path);
    else safeRemoveItem(FOLDER_KEY);
  };
  const chooseFolder = async () => {
    try {
      const picked = await pickSaveFolder(tr("saves_pick_folder"), folder || undefined);
      if (picked) changeFolder(picked);
    } catch (e) {
      setError(errorText(tr, e));
    }
  };

  const stop = async (id: string) => {
    setStopping(id);
    try {
      await cancelConsoleBackup(id);
    } catch (e) {
      setStopping(null);
      setError(errorText(tr, e));
    }
  };

  const start = async () => {
    setError(null);
    logAction("backup: console backup");
    const a = useActivity.getState().start("console_backup", addr, { addr });
    // The last one's figures are not this one's.
    setAct(a);
    try {
      const first = await startConsoleBackup(addr, folder || undefined);
      void followConsoleBackup(a, first.id, first);
    } catch (e) {
      useActivity.getState().finish(a, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
    }
  };

  const running = job?.state === "running";
  /** Left out besides the games' saves, which are named. */
  const others = job ? job.skipped.length - job.savesMissing.length : 0;
  return (
    <Card
      title={tr("cbackup_title")}
      actions={
        running ? (
          <Button variant="ghost" loading={stopping === job.id} disabled={stopping === job.id} onClick={() => void stop(job.id)}>
            {tr(stopping === job.id ? "helper_stopping" : "cancel")}
          </Button>
        ) : (
          <Button variant="primary" onClick={() => void start()}>
            <DatabaseBackup className="h-4 w-4" aria-hidden />
            {tr("cbackup_start")}
          </Button>
        )
      }
    >
      <div className="flex flex-col gap-3 text-sm">
        <p className="text-[var(--color-muted)]">{tr("cbackup_hint")}</p>
        <div className="flex flex-wrap items-center gap-2" data-testid="cbackup-folder">
          <span className="min-w-0 break-all">
            {folder ? tr("auto_backup_folder_now", { folder }) : tr("cbackup_folder_default")}
          </span>
          {canPickFolder() ? (
            <Button disabled={running} onClick={() => void chooseFolder()}>
              <FolderOpen className="h-4 w-4" aria-hidden />
              {tr("auto_backup_choose")}
            </Button>
          ) : (
            <BrowseEngine kind="folder" disabled={running} onPick={changeFolder} />
          )}
          {folder && (
            <Button variant="ghost" disabled={running} onClick={() => changeFolder("")}>
              {tr("cbackup_folder_reset")}
            </Button>
          )}
        </div>
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        {job && (
          <div className="flex flex-col gap-2">
            <p>
              {running
                ? tr("cbackup_running", { step: tr(`cbackup_step_${job.step}`), files: job.files, size: formatBytes(job.bytes) })
                : job.state === "done"
                  ? tr("cbackup_done", { files: job.files, size: formatBytes(job.bytes) })
                  : job.state === "cancelled"
                    ? tr("cbackup_stopped")
                    : `${tr("cbackup_failed")}\n${tr("err_details", { details: job.error ?? "" })}`}
            </p>
            {running && <ProgressBar key={job.id} label={tr("cbackup_title")} value={backupPercent(job)} />}
            {job.folder && (
              <p className="flex flex-wrap items-center gap-2 text-xs text-[var(--color-muted)]">
                <span className="font-mono" dir="ltr">
                  {job.folder}
                </span>
                {job.state === "done" && canShowInFolder() && (
                  <Button variant="ghost" className="min-h-7 px-2 py-0.5 text-xs" onClick={() => void showInFolder(job.folder).catch(() => undefined)}>
                    <FolderOpen className="h-3.5 w-3.5" aria-hidden />
                    {tr("show_in_folder")}
                  </Button>
                )}
              </p>
            )}
            {!running && job.savesMissing.length > 0 && <SavesMissing addr={addr} ids={job.savesMissing} />}
            {others > 0 && <p className="text-xs text-[var(--color-warn)]">{tr("cbackup_skipped", { n: others })}</p>}
          </div>
        )}
        <div>
          <h3 className="mb-1 font-medium">{tr("restore_steps_title")}</h3>
          <ol className="list-decimal ps-5 text-[var(--color-muted)]">
            {STEPS.map((k) => (
              <li key={k}>{tr(k)}</li>
            ))}
          </ol>
        </div>
      </div>
    </Card>
  );
}
