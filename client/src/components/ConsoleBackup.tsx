import { useEffect, useState } from "react";
import { DatabaseBackup, FolderOpen } from "lucide-react";
import { cancelConsoleBackup, consoleBackupStatus, startConsoleBackup, EngineError, type ConsoleBackupStatus } from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { ProgressBar } from "./ProgressBar";
import { logAction } from "../lib/appLog";
import { canShowInFolder, showInFolder } from "../lib/desktop";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { errorWords, useActivity } from "../state/activity";
import { useTr } from "../state/lang";

const STEPS = ["restore_step_1", "restore_step_2", "restore_step_3", "restore_step_4", "restore_step_5"];

/** A copy of the PS4 on this computer before a reset, and the steps to put it back by hand. */
export function ConsoleBackup({ addr }: { addr: string }) {
  const tr = useTr();
  const [job, setJob] = useState<ConsoleBackupStatus | null>(null);
  const [act, setAct] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!job || job.state !== "running") return;
    const t = setTimeout(() => {
      consoleBackupStatus(job.id, { quiet: true })
        .then((s) => {
          setJob(s);
          if (s.state !== "running" && act) {
            const { finish } = useActivity.getState();
            if (s.state === "done") finish(act, "done", { bytes: s.bytes, totalBytes: s.bytes });
            else if (s.state === "cancelled") finish(act, "stopped");
            else finish(act, "failed", { error: s.error ?? "" });
          }
        })
        .catch((e: unknown) => {
          // The engine started again meanwhile: the backup ended with the one that ran it.
          if (e instanceof EngineError && e.status === 404) {
            setJob({ ...job, state: "failed", error: e.message });
            if (act) useActivity.getState().finish(act, "failed", { error: errorWords(e) });
          } else {
            // Not answering now: asked again.
            setJob({ ...job });
          }
        });
    }, 1000);
    return () => clearTimeout(t);
  }, [job, act]);

  const start = async () => {
    setError(null);
    logAction("backup: console backup");
    const a = useActivity.getState().start("console_backup", addr, { addr });
    setAct(a);
    try {
      setJob(await startConsoleBackup(addr));
    } catch (e) {
      useActivity.getState().finish(a, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
    }
  };

  const running = job?.state === "running";
  return (
    <Card
      title={tr("cbackup_title")}
      actions={
        running ? (
          <Button variant="ghost" onClick={() => job && void cancelConsoleBackup(job.id).catch(() => undefined)}>
            {tr("cancel")}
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
            {running && <ProgressBar label={tr("cbackup_title")} value={null} />}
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
            {job.skipped.length > 0 && <p className="text-xs text-[var(--color-warn)]">{tr("cbackup_skipped", { n: job.skipped.length })}</p>}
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
