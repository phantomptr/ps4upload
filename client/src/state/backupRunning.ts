/**
 * An automatic save backup while the engine runs it, whoever started it, among the running jobs: how
 * far it is, with a Stop. Only finished ones came into Activity (engineTimers.ts), so with Docker
 * nothing said that a restart now would cut one off. The entry goes when the run ends; what it did
 * is written by engineTimers.ts.
 */
import { cancelBackupRuns, lastBackupRun, type BackupRunSummary } from "../api/engine";
import { setStopper, useActivity } from "./activity";
import { tr } from "./lang";

const IDLE_MS = 15_000;
const RUNNING_MS = 3_000;

const shown = () => useActivity.getState().entries.find((e) => e.kind === "save_backup" && e.engineRun && e.outcome === "running");

/** The entry for the last run as it is now. True while it runs. Exported for tests. */
export function noteBackupRun(last: { host: string; summary: BackupRunSummary } | null): boolean {
  const run = last?.summary.state === "running" ? last.summary : null;
  const was = shown();
  if (was && was.engineRun !== run?.id) useActivity.getState().drop(was.id);
  if (!run || !last) return false;
  const { start, update } = useActivity.getState();
  const progress = { bytes: run.bytes_done, totalBytes: run.bytes_total };
  if (was?.engineRun === run.id) {
    update(was.id, progress);
    return true;
  }
  const id = start("save_backup", tr("auto_backup_activity"), { addr: last.host || undefined, engineRun: run.id, ...progress });
  setStopper(id, () => void cancelBackupRuns().catch(() => {}));
  return true;
}

let started = false;

/** Looks every 15 s, every 3 s while one runs, and not at all in a hidden window without one. */
export function startBackupRunningWatch(): void {
  if (started || typeof window === "undefined") return;
  started = true;
  let running = false;
  const loop = async () => {
    if (running || document.visibilityState !== "hidden") {
      try {
        running = noteBackupRun(await lastBackupRun());
      } catch {
        // The engine is not there: whether it still runs is not known, and it is asked again.
      }
    }
    setTimeout(() => void loop(), running ? RUNNING_MS : IDLE_MS);
  };
  void loop();
}
