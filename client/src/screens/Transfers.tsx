import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Link } from "react-router";

/** Below this an upload on a home network is slow: Transfers links to the network check. */
const SLOW_BPS = 5 * 1024 * 1024;
import clsx from "clsx";
import { ChevronsUp, Loader2, Pause, Play, RotateCcw, X } from "lucide-react";
import { startCopyTo, type Transfer } from "../api/engine";
import { RemoteSends } from "../components/RemoteSends";
import { BottleneckLine, ChangedFiles, DamagedLine, EtaBreakdown, MirrorButton, SlowTransferHint, TransferFileList } from "../components/TransferExtras";
import { useUploadElsewhere } from "../components/UploadElsewhereDialog";
import { useUploadSettings } from "../state/uploadSettings";
import { DiscardUnfinished } from "../components/DiscardUnfinished";
import { Button, ErrorCard, RateFigures, Spinner } from "../components";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { ProgressBar } from "../components/ProgressBar";
import { SpeedLimitCard } from "../components/SpeedLimitCard";
import { QueueCard } from "../components/QueueCard";
import { RunningLinkLists, useRunning } from "../components/RunningJobs";
import { formatBytes, formatDuration, formatSpeed, percent, secondsLeft } from "../lib/format";
import { explainReason, plainText } from "../lib/errorText";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { localBaseName } from "../lib/ps4Path";
import { spacePlanLink } from "../lib/spacePlan";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { followTransfers, isFollowed, useActivity } from "../state/activity";
import { orderTransfers, transfersSummary, useTransfers } from "../state/transfers";
import { pressesFor, type TransferPress } from "../lib/transferControls";

const STATE_KEY: Record<Transfer["state"], string> = {
  queued: "transfer_queued",
  running: "transfer_running",
  paused: "transfer_paused",
  done: "transfer_done",
  failed: "transfer_failed",
  cancelled: "transfer_cancelled",
};

const PRESS_LABEL: Record<TransferPress, string> = {
  pause: "transfer_pause",
  resume: "transfer_resume",
  send_now: "transfer_send_now",
  cancel: "cancel",
  retry: "retry",
};

const PRESS_HINT: Record<TransferPress, string> = {
  pause: "transfer_pause_hint",
  resume: "transfer_resume_hint",
  send_now: "transfer_send_now_hint",
  cancel: "transfer_cancel_hint",
  retry: "retry_resumes",
};

const PRESS_ICON: Record<TransferPress, ReactNode> = {
  pause: <Pause className="h-4 w-4" aria-hidden />,
  resume: <Play className="h-4 w-4" aria-hidden />,
  send_now: <ChevronsUp className="h-4 w-4" aria-hidden />,
  cancel: <X className="h-4 w-4" aria-hidden />,
  retry: <RotateCcw className="h-4 w-4" aria-hidden />,
};

/** The finished uploads cleared off this device's list. */
const CLEARED_KEY = "ps4upload.transfers.cleared.v1";

function readCleared(): ReadonlySet<string> {
  try {
    const v: unknown = JSON.parse(safeGetItem(CLEARED_KEY) ?? "[]");
    return new Set(Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

/** A transfer's own name: the engine counts its ids again from t1 each time it starts. */
function keyOf(t: Transfer): string {
  return `${t.id}:${t.jobId ?? ""}`;
}

/** Over for good: done, or cancelled. A failed one stays for its Retry. */
function isClearable(t: Transfer): boolean {
  return t.state === "done" || t.state === "cancelled";
}

/** Activity & Logs › Tasks › Now: the engine's queue and every upload. */
export default function Transfers() {
  return <TransfersView />;
}

/** This PS4's uploads, on Upload & Install; nothing while there are none. The queue is not
 *  repeated there: its installs are the list above. */
export function UploadList({ addr }: { addr: string }) {
  return <TransfersView only={addr} />;
}

function TransfersView({ only }: { only?: string }) {
  const tr = useTr();
  const { state, cancel, retry, pause, resume, sendNow, refresh } = useTransfers();
  const linkLists = useRunning().filter((e) => e.kind === "link_list");
  const consoles = useConsolesStore((s) => s.consoles);
  // Finished uploads cleared here: out of this device's list (the engine keeps its last ones, for
  // a retry and for the jobs that still look at them).
  const [cleared, setCleared] = useState<ReadonlySet<string>>(readCleared);
  const mine = only ? state.items.filter((t) => t.addr === only) : state.items;
  const items = orderTransfers(mine).filter((t) => !(cleared.has(keyOf(t)) && isClearable(t)));
  const clearable = items.filter(isClearable);
  const clear = () => {
    // Only the ones the engine still lists are worth keeping.
    const next = [...state.items.filter((t) => cleared.has(keyOf(t)) && isClearable(t)), ...clearable].map(keyOf);
    safeSetItem(CLEARED_KEY, JSON.stringify(next));
    setCleared(new Set(next));
  };
  const sum = transfersSummary(mine);
  const elsewhere = useUploadElsewhere();
  const loadSettings = useUploadSettings((s) => s.load);
  // The speed limit as it is now, for the slow-upload hint.
  useEffect(() => {
    void loadSettings();
  }, [loadSettings]);
  const jobsKey = state.items.map((t) => t.jobId ?? "").join(",");
  const ownJobs = useMemo(() => new Set(jobsKey.split(",").filter(Boolean)), [jobsKey]);

  // A copy whose name was taken over there: the same copy into another folder.
  const copyElsewhere = async (t: Transfer) => {
    if (!t.fromAddr) return;
    const folder = await elsewhere.pick(t.addr, t.dest, localBaseName(t.src));
    if (!folder) return;
    try {
      const id = await startCopyTo(t.fromAddr, t.src, t.addr, folder);
      const act = useActivity
        .getState()
        .start("copy_to_ps4", localBaseName(t.src), { addr: t.addr, fromAddr: t.fromAddr, detail: folder, transfers: [id] });
      followTransfers(act, [id]);
      void refresh();
    } catch {
      // Said on the new row's place: the old one stays for Retry.
    }
  };

  // A retried upload is a new entry in Activity.
  const retryAndFollow = async (t: Transfer) => {
    if (!(await retry(t.id)) || isFollowed(t.id)) return;
    const act = useActivity
      .getState()
      .start(t.fromAddr ? "copy_to_ps4" : t.archive ? "extract" : "upload", localBaseName(t.src), {
        addr: t.addr,
        fromAddr: t.fromAddr,
        detail: t.dest,
        transfers: [t.id],
      });
    followTransfers(act, [t.id]);
  };

  const consoleName = (addr: string) => {
    const c = consoles.find((x) => x.addr === addr);
    return c?.name || tr("ps4_default_name");
  };

  if (only && items.length === 0) return null;
  const Frame = only ? "section" : "div";
  return (
    <Frame className={only ? "flex flex-col gap-4" : "app-page flex flex-col gap-4"} aria-label={only ? tr("activity_filter_upload") : undefined} data-testid={only ? "send-uploads" : undefined}>
      {only ? (
        <h2 className="text-[0.9375rem] font-semibold tracking-[-0.01em]">{tr("activity_filter_upload")}</h2>
      ) : (
      <PageHeader title={tr("nav_transfers")} description={tr("transfers_intro")} />
      )}

      {state.pollError && (
        <ErrorCard words={plainText(tr, state.pollError)} onRetry={() => void refresh()} />
      )}

      {!state.loaded && (
        <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Spinner />
          {tr("loading")}
        </p>
      )}

      {!only && <RunningLinkLists entries={linkLists} />}

      {state.loaded && items.length === 0 && linkLists.length === 0 && !state.pollError && (
        <Card title={tr("transfers_empty_title")}>
          <p className="text-sm text-[var(--color-muted)]">{tr("transfers_empty_body")}</p>
          <Link
            to="/files"
            className="mt-3 inline-flex text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
          >
            {tr("open_files")}
          </Link>
        </Card>
      )}

      {elsewhere.dialog}

      {!only && <QueueCard />}

      {!only && <RemoteSends ownJobs={ownJobs} />}

      <SpeedLimitCard />

      {items.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-[var(--color-muted)]">
          {sum.active > 0 ? (
            <>
              {tr("transfers_summary_count", { count: sum.active })}
              {sum.runningKey && (
                <RateFigures id={`transfers:${sum.runningKey}`} done={sum.done} total={sum.total} prefix=" · " />
              )}
            </>
          ) : (
            tr("transfers_summary_idle")
          )}
        </p>
        {clearable.length > 0 && (
          <Button variant="ghost" size="sm" onClick={clear} data-testid="transfers-clear">
            {tr("install_clear_done")}
          </Button>
        )}
        </div>
      )}

      <ul className="flex flex-col gap-3">
        {items.map((t) => {
          const pending = state.pending[t.id];
          const actionError = state.actionError[t.id];
          const pct = percent(t.bytesDone, t.bytesTotal);
          const left = t.state === "running" ? secondsLeft(t.bytesDone, t.bytesTotal, t.speedBps) : null;
          const tone =
            t.state === "done"
              ? "good"
              : t.state === "failed"
                ? "bad"
                : t.state === "cancelled" || t.state === "paused"
                  ? "idle"
                  : "warn";
          const run = (p: TransferPress) => {
            if (p === "retry") void retryAndFollow(t);
            else void { cancel, pause, resume, send_now: sendNow }[p](t.id);
          };
          return (
            <li key={t.id} className="surface-panel flex flex-col gap-2 p-4">
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="min-w-0 flex-[1_1_12rem]">
                  <p className="truncate text-sm font-medium" dir="auto" title={t.src}>
                    {localBaseName(t.src)}
                  </p>
                  <p className="truncate text-xs text-[var(--color-muted)]">
                    {t.fromAddr
                      ? tr("transfer_from_to", { from: consoleName(t.fromAddr), to: consoleName(t.addr) })
                      : tr(t.archive ? "transfer_extract_to" : "transfer_to", { name: consoleName(t.addr) })}{" "}
                    <span className="font-mono" dir="ltr">
                      {t.dest}
                    </span>
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-1">
                  {pressesFor(t, state.items).map((p) => (
                    <Button
                      key={p}
                      variant="ghost"
                      onClick={() => run(p)}
                      disabled={!!pending}
                      title={tr(PRESS_HINT[p])}
                    >
                      {pending === p ? (
                        <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                      ) : (
                        PRESS_ICON[p]
                      )}
                      {tr(PRESS_LABEL[p])}
                    </Button>
                  ))}
                </div>
              </div>

              <ProgressBar
                label={localBaseName(t.src)}
                value={t.state === "done" ? 100 : t.bytesTotal > 0 ? pct : t.state === "running" ? null : 0}
                tone={t.state === "done" ? "good" : t.state === "failed" ? "bad" : t.state === "cancelled" ? "muted" : "accent"}
              />

              <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-[var(--color-muted)]">
                <StatusDot tone={tone} label={tr(STATE_KEY[t.state])} />
                <span dir="ltr">
                  {formatBytes(t.bytesDone)}
                  {t.bytesTotal > 0 && ` / ${formatBytes(t.bytesTotal)} (${pct}%)`}
                </span>
                {t.filesTotal > 1 && (
                  <span>{tr("files_progress", { done: t.filesDone, total: t.filesTotal })}</span>
                )}
                {t.state === "running" && <span dir="ltr">{formatSpeed(t.speedBps)}</span>}
                {left !== null && !t.writtenBps && <span>{tr("time_left", { time: formatDuration(left) })}</span>}
              </div>

              {t.state === "running" && !t.stalled && <EtaBreakdown t={t} />}
              {t.state === "running" && !t.stalled && <BottleneckLine cause={t.bottleneck} />}
              {t.state === "running" && !t.stalled && <SlowTransferHint t={t} />}
              <TransferFileList t={t} />

              {t.state === "running" && !t.stalled && !t.bottleneck && t.speedBps > 0 && t.speedBps < SLOW_BPS && (
                <p className="text-xs text-[var(--color-muted)]">
                  <Link to="/connection?tab=health&focus=network" className="text-[var(--color-accent-bright)] hover:underline">
                    {tr("transfer_why_slow")}
                  </Link>
                </p>
              )}
              {t.state === "running" && t.stalled && (
                <p role="status" className="text-sm text-[var(--color-warn)]">
                  {tr("transfer_stalled", { time: formatDuration(t.stalledS ?? 0) })}
                </p>
              )}
              {t.state === "paused" && (
                <p className="text-xs text-[var(--color-muted)]">
                  {tr(t.pausedBy === "send_now" ? "transfer_paused_send_now" : "transfer_paused_hint")}
                </p>
              )}
              {t.sendNow && t.state === "queued" && (
                <p className="text-xs text-[var(--color-muted)]">{tr("transfer_send_now_next")}</p>
              )}
              {t.state === "failed" && t.error && (
                <p className={clsx("error-text text-sm text-[var(--color-bad)]")}>
                  {plainText(tr, explainReason(t.reason, t.error))}
                </p>
              )}
              {t.state === "failed" && (
                <p className="text-xs text-[var(--color-muted)]">{tr("retry_resumes")}</p>
              )}
              {/* Retry alone fails again until there is room. */}
              {t.state === "failed" && explainReason(t.reason, t.error).key === "err_no_space" && (
                <div>
                  <Link
                    to={spacePlanLink(Math.max(0, t.bytesTotal - t.bytesDone))}
                    className="inline-flex min-h-8 items-center rounded-[var(--radius-control)] bg-[var(--color-surface-3)] px-3 text-xs font-medium"
                    data-testid="transfer-make-room"
                  >
                    {tr("install_fix_free_space")}
                  </Link>
                </div>
              )}
              {t.state === "failed" && t.fromAddr && t.reason === "exists" && (
                <div>
                  <Button variant="ghost" size="sm" onClick={() => void copyElsewhere(t)} data-testid="copy-elsewhere">
                    {tr("upload_elsewhere_title")}
                  </Button>
                </div>
              )}
              <DamagedLine t={t} />
              <ChangedFiles t={t} />
              {(t.state === "running" || t.state === "done") && <MirrorButton t={t} />}
              {t.fromAddr && <DiscardUnfinished transfer={t} />}
              {actionError && (
                <p role="alert" className="text-sm text-[var(--color-bad)]">
                  {plainText(tr, actionError)}
                </p>
              )}
            </li>
          );
        })}
      </ul>
    </Frame>
  );
}
