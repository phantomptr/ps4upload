// The automatic backups' run record on the card (what happened to a run that did not go through,
// with Continue) and the Backup progress view: each game and folder in each place, with Retry,
// Cancel, Continue and the last runs.

import { useCallback, useEffect, useRef, useState } from "react";
import { Activity, Play, RotateCcw, Square } from "lucide-react";

import {
  backupRuns,
  backupRunsAgain,
  cancelBackupRuns,
  type BackupPlace,
  type BackupRunSummary,
  type BackupRunsView,
  type BackupStep,
} from "../../api/engine";
import { formatBytes, formatDuration } from "../../lib/format";
import { formatDate } from "../../lib/formatDate";
import { engineWords, errorText } from "../../lib/errorText";
import {
  overall,
  pressOnce,
  retryable,
  rows,
  shouldPoll,
  SpeedMeter,
  stoppedNote,
  type Row,
  type RowFilter,
  type StoppedNote,
} from "../../lib/backupProgress";
import { useTr, type Translator } from "../../state/lang";
import { Button } from "../Button";
import { Dialog } from "../Dialog";
import { ProgressBar } from "../ProgressBar";
import { SegmentedControl } from "../SegmentedControl";

/** How often a run being shown is asked about while it runs. */
const POLL_MS = 2000;

function usePageVisible(): boolean {
  const [visible, setVisible] = useState(() => typeof document === "undefined" || document.visibilityState !== "hidden");
  useEffect(() => {
    const on = () => setVisible(document.visibilityState !== "hidden");
    document.addEventListener("visibilitychange", on);
    return () => document.removeEventListener("visibilitychange", on);
  }, []);
  return visible;
}

/** The engine's record of the runs. Asked once (and again when `nudge` changes); while `follow`
 *  is on and a run runs, every few seconds while the page is shown. `supported` is false for an
 *  engine without it. */
export function useBackupRuns(follow: boolean, nudge?: unknown) {
  const tr = useTr();
  const [view, setView] = useState<BackupRunsView | null>(null);
  const [supported, setSupported] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const visible = usePageVisible();
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const refresh = useCallback(async () => {
    try {
      const v = await backupRuns();
      if (!live.current) return;
      setView(v);
      setSupported(true);
      setError(null);
    } catch (e) {
      if (!live.current) return;
      const msg = e instanceof Error ? e.message : String(e);
      // An older engine has no such route.
      if (/HTTP 404|not found/i.test(msg)) setSupported(false);
      else setError(errorText(tr, e));
    }
  }, [tr]);
  useEffect(() => {
    void refresh();
  }, [refresh, nudge]);
  const polling = follow && shouldPoll(view, visible);
  useEffect(() => {
    if (!polling) return;
    const id = window.setInterval(() => void refresh(), POLL_MS);
    return () => window.clearInterval(id);
  }, [polling, refresh]);
  const cancel = useCallback(async () => {
    try {
      await cancelBackupRuns();
    } catch (e) {
      setError(errorText(tr, e));
    }
    await refresh();
  }, [refresh, tr]);
  // One press at a time, until the run it started shows.
  const pressing = useRef(false);
  const again = useCallback(
    (ids?: string[]) =>
      pressOnce(pressing, async () => {
        try {
          await backupRunsAgain(ids);
          setError(null);
        } catch (e) {
          setError(errorText(tr, e));
        }
        // The run starts in the background: ask again shortly to show it running.
        await new Promise((r) => window.setTimeout(r, 700));
        await refresh();
      }),
    [refresh, tr],
  );
  return { view, supported, error, refresh, cancel, again };
}

export function placeLabel(p: BackupPlace, tr: Translator): string {
  if (p === "share") return tr("saves_server_server", undefined, "Server");
  if (p === "drive") return tr("backup_place_drive_ps4", undefined, "PS4 drive");
  return tr("backup_place_local", undefined, "This computer");
}

export function stepLabel(step: BackupStep, pct: number | null, tr: Translator): string {
  switch (step) {
    case "reading":
      return tr("backup_step_reading_ps4", undefined, "Reading from the PS4");
    case "copying":
      return pct === null
        ? tr("backup_step_copying_plain", undefined, "Copying")
        : tr("backup_step_copying", { pct }, "Copying {pct}%");
    case "checking":
      return tr("backup_step_checking", undefined, "Checking");
    case "verified":
      return tr("backup_step_verified", undefined, "Verified");
    case "failed":
      return tr("backup_step_failed", undefined, "Failed");
    case "skipped":
      return tr("backup_step_skipped", undefined, "Skipped");
    default:
      return tr("backup_step_waiting", undefined, "Waiting");
  }
}

function whyLabel(code: string, tr: Translator): string {
  switch (code) {
    case "console_gone":
      return tr("backup_why_console_gone_ps4", undefined, "the PS4 stopped answering");
    case "interrupted":
      return tr("backup_why_interrupted", undefined, "the app's engine stopped (closed or restarted)");
    case "cancelled":
      return tr("backup_why_cancelled", undefined, "it was cancelled");
    default:
      return tr("backup_why_other", undefined, "it did not finish");
  }
}

function triggerLabel(trigger: string, tr: Translator): string {
  switch (trigger) {
    case "manual":
      return tr("auto_backup_now");
    case "closed":
      return tr("saves_server_trigger_closed", undefined, "a game was closed");
    case "interval":
    case "auto":
      return tr("saves_server_trigger_interval", undefined, "on schedule");
    case "continue":
      return tr("backup_trigger_continue", undefined, "Continue");
    case "retry":
      return tr("backup_trigger_retry", undefined, "Retry");
    default:
      return trigger;
  }
}

function stateLabel(s: BackupRunSummary["state"], tr: Translator): string {
  switch (s) {
    case "running":
      return tr("backup_state_running", undefined, "running");
    case "done":
      return tr("backup_state_done", undefined, "finished");
    case "stopped":
      return tr("backup_state_stopped", undefined, "stopped");
    case "cancelled":
      return tr("backup_state_cancelled", undefined, "cancelled");
    default:
      return tr("backup_state_interrupted", undefined, "interrupted");
  }
}

/** "The last backup stopped after 7 of 66 saves: the PS4 stopped answering at 03:12." */
export function stoppedText(note: StoppedNote, tr: Translator): string {
  return tr(
    "backup_stopped_note",
    { done: note.done, total: note.total, why: whyLabel(note.code, tr), time: formatDate(note.at, "time-short") },
    "The last backup stopped after {done} of {total} saves: {why} at {time}.",
  );
}

/** On the card: what happened to a run that did not go through, with Continue, and the way to the
 *  progress view. Nothing for an engine without runs. */
export function BackupRunBar({
  runs,
  running,
  onOpen,
  onStarted,
}: {
  runs: ReturnType<typeof useBackupRuns>;
  /** The card's own "a backup runs". */
  running: boolean;
  onOpen: () => void;
  /** Continue was pressed: the card follows the run. */
  onStarted?: () => void;
}) {
  const tr = useTr();
  if (!runs.supported) return null;
  const note = running ? null : stoppedNote(runs.view);
  const hasRun = !!runs.view?.run;
  if (!note && !hasRun && !running) return null;
  return (
    <div className="flex flex-wrap items-center gap-2 text-xs" data-testid="auto-backup-run">
      {note && (
        <p className="min-w-0 flex-1 basis-[14rem] text-[var(--color-warn)]" data-testid="auto-backup-run-stopped">
          {stoppedText(note, tr)}
        </p>
      )}
      {note?.canContinue && (
        <Button
          size="sm"
          leftIcon={<Play size={12} aria-hidden />}
          onClick={() => void runs.again().then(() => onStarted?.())}
          data-testid="auto-backup-run-continue"
        >
          {tr("backup_progress_continue", undefined, "Continue backup")}
        </Button>
      )}
      {(hasRun || running) && (
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<Activity size={12} aria-hidden />}
          onClick={onOpen}
          data-testid="auto-backup-run-open"
        >
          {tr("backup_progress_open", undefined, "Backup progress")}
        </Button>
      )}
    </div>
  );
}

function RowView({
  row,
  name,
  userName,
  canRetry,
  onRetry,
}: {
  row: Row;
  name: (titleId: string) => string | undefined;
  userName: (userId: number) => string | undefined;
  canRetry: boolean;
  onRetry: () => void;
}) {
  const tr = useTr();
  const tone =
    row.step === "failed" ? "text-[var(--color-bad)]" : row.step === "verified" ? "text-[var(--color-good)]" : "";
  const game = name(row.title_id);
  const who = row.user_id ? (userName(row.user_id) ?? row.user_id.toString(16).padStart(8, "0")) : null;
  return (
    <li className="border-b border-[var(--color-border)] py-2 last:border-b-0" data-testid="backup-progress-row">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className="min-w-0 flex-1 basis-[12rem] truncate text-sm" title={row.path}>
          {row.kind === "folder" ? row.path : game ? `${game} (${row.title_id})` : row.title_id}
          {who && <span className="text-[var(--color-muted)]"> · {who}</span>}
        </span>
        {row.size > 0 && <span className="text-xs text-[var(--color-muted)]">{formatBytes(row.size)}</span>}
        <span className={`text-xs ${tone}`}>{stepLabel(row.step, row.pct, tr)}</span>
        {canRetry && row.outcome === "failed" && (
          <Button variant="ghost" size="sm" leftIcon={<RotateCcw size={12} aria-hidden />} onClick={onRetry}>
            {tr("backup_progress_retry", undefined, "Retry")}
          </Button>
        )}
      </div>
      {row.places.length > 0 && (
        <div className="mt-1 flex flex-wrap gap-x-3 text-xs text-[var(--color-muted)]">
          {row.places.map((p) => (
            <span key={p.place} title={p.error ? engineWords(tr, undefined, p.error) : undefined}>
              {placeLabel(p.place, tr)}: {stepLabel(p.step, p.pct, tr)}
            </span>
          ))}
        </div>
      )}
      {row.error && row.outcome !== "verified" && (
        <p className="error-text mt-1 break-words text-xs text-[var(--color-bad)]">{engineWords(tr, undefined, row.error)}</p>
      )}
    </li>
  );
}

/** The Backup progress view: how the run goes overall and for each game in each place. */
export function BackupProgressDialog({
  onClose,
  name = () => undefined,
  userName = () => undefined,
}: {
  onClose: () => void;
  /** A game's name, where known. */
  name?: (titleId: string) => string | undefined;
  /** A user's name, where known. */
  userName?: (userId: number) => string | undefined;
}) {
  const tr = useTr();
  const runs = useBackupRuns(true);
  const [filter, setFilter] = useState<RowFilter>("all");
  const meter = useRef(new SpeedMeter());
  const [speed, setSpeed] = useState<number | null>(null);
  const view = runs.view;
  const run = view?.run ?? null;
  useEffect(() => {
    if (view?.run && view.summary) setSpeed(meter.current.sample(view.run.id, view.summary.bytes_done, view.now));
  }, [view]);
  const all = overall(view ?? { run: null, summary: null, history: [], now: 0 }, speed);
  const shown = rows(run, filter);
  const failed = retryable(run);
  const note = stoppedNote(view);
  const running = run?.state === "running";
  const title = tr("backup_progress_title_local", undefined, "Backup progress: automatic backups");
  const footer = (
    <>
      {running && (
        <Button leftIcon={<Square size={12} aria-hidden />} onClick={() => void runs.cancel()}>
          {tr("backup_progress_cancel", undefined, "Cancel backup")}
        </Button>
      )}
      {!running && failed.length > 0 && (
        <Button leftIcon={<RotateCcw size={12} aria-hidden />} onClick={() => void runs.again(failed)}>
          {tr("backup_progress_retry_failed", { n: failed.length }, "Retry failed ({n})")}
        </Button>
      )}
      {!running && (view?.summary?.left ?? 0) > 0 && (
        <Button variant="primary" leftIcon={<Play size={12} aria-hidden />} onClick={() => void runs.again()}>
          {tr("backup_progress_continue", undefined, "Continue backup")}
        </Button>
      )}
    </>
  );
  return (
    <Dialog title={title} titleIcon={<Activity size={16} aria-hidden />} onClose={onClose} wide footer={footer}>
      <div data-testid="backup-progress">
        {runs.error && <p className="mb-2 text-xs text-[var(--color-bad)]">{runs.error}</p>}
        {!run || !all ? (
          <p className="text-sm text-[var(--color-muted)]">{tr("backup_progress_none", undefined, "No backup has run yet.")}</p>
        ) : (
          <>
            <div className="mb-1 flex flex-wrap items-baseline gap-x-3 gap-y-1 text-sm">
              <span className="font-semibold">
                {tr("backup_progress_saves", { done: all.done, total: all.total }, "{done} of {total} saves")}
              </span>
              <span className="text-[var(--color-muted)]">
                {tr("backup_progress_bytes", { done: formatBytes(all.bytesDone), total: formatBytes(all.bytesTotal) }, "{done} of {total}")}
              </span>
              {all.speed !== null && (
                <span className="text-[var(--color-muted)]">
                  {tr("backup_progress_speed", { speed: formatBytes(all.speed) }, "{speed}/s")}
                </span>
              )}
              <span className="text-[var(--color-muted)]">
                {tr("backup_progress_elapsed", { time: formatDuration(all.elapsedMs / 1000) }, "Elapsed {time}")}
              </span>
              {all.leftMs !== null && (
                <span className="text-[var(--color-muted)]">
                  {tr("backup_progress_left", { time: formatDuration(all.leftMs / 1000) }, "About {time} left")}
                </span>
              )}
            </div>
            <ProgressBar
              value={all.total > 0 ? ((all.done + all.failed + all.skipped) / all.total) * 100 : running ? null : 100}
              tone={all.failed > 0 ? "bad" : running ? "accent" : "good"}
              label={title}
            />
            <p className="mt-1 text-xs text-[var(--color-muted)]">
              {[
                `${triggerLabel(run.trigger, tr)} · ${formatDate(run.started_at)} · ${stateLabel(run.state, tr)}`,
                all.failed > 0 ? tr("backup_progress_failed_n", { n: all.failed }, "{n} failed") : null,
                all.skipped > 0 ? tr("backup_progress_skipped_n", { n: all.skipped }, "{n} skipped") : null,
                all.left > 0 ? tr("backup_progress_waiting_n", { n: all.left }, "{n} still to do") : null,
              ]
                .filter(Boolean)
                .join(" · ")}
            </p>
            {note && <p className="mt-1 text-xs text-[var(--color-warn)]">{stoppedText(note, tr)}</p>}
            {Object.entries(run.unreached ?? {}).map(([host, why]) => (
              <p key={host} className="mt-1 break-words text-xs text-[var(--color-bad)]">
                {tr("backup_progress_unreached", { console: host, why }, "{console} could not be reached: {why}")}
              </p>
            ))}
            <div className="mt-3">
              <SegmentedControl
                value={filter}
                onChange={(v) => setFilter(v as RowFilter)}
                ariaLabel={tr("backup_progress_filter", undefined, "Show")}
                segments={[
                  { value: "all", label: tr("backup_progress_filter_all", undefined, "All") },
                  { value: "failed", label: tr("backup_progress_filter_failed", undefined, "Failed") },
                  { value: "left", label: tr("backup_progress_filter_left", undefined, "To do") },
                  { value: "verified", label: tr("backup_progress_filter_verified", undefined, "Verified") },
                ]}
              />
            </div>
            <ul className="mt-2 max-h-[50vh] overflow-y-auto pe-1">
              {shown.map((r) => (
                <RowView
                  key={r.id}
                  row={r}
                  name={name}
                  userName={userName}
                  canRetry={!running}
                  onRetry={() => void runs.again([r.id])}
                />
              ))}
            </ul>
          </>
        )}
        {(view?.history.length ?? 0) > 1 && (
          <details className="mt-3 text-xs">
            <summary className="cursor-pointer text-[var(--color-muted)]">
              {tr("backup_progress_history", undefined, "Earlier runs")}
            </summary>
            <ul className="mt-1 flex flex-col gap-0.5">
              {view!.history.map((h) => (
                <li key={h.id} className="text-[var(--color-muted)]">
                  {tr(
                    "backup_history_row",
                    {
                      when: formatDate(h.started_at),
                      why: `${triggerLabel(h.trigger, tr)}, ${stateLabel(h.state, tr)}`,
                      ok: h.verified,
                      failed: h.failed,
                      left: h.left,
                    },
                    "{when} ({why}): {ok} verified, {failed} failed, {left} left",
                  )}
                  {h.reason_code && h.state !== "done" ? ` · ${whyLabel(h.reason_code, tr)}` : ""}
                  {h.first_error ? ` · ${h.first_error}` : ""}
                </li>
              ))}
            </ul>
          </details>
        )}
      </div>
    </Dialog>
  );
}
