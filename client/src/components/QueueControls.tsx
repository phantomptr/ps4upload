import { useState } from "react";
import { Play, RotateCcw, Square, Trash2 } from "lucide-react";
import {
  cancelTransfer,
  pauseQueueItem,
  pauseTransfer,
  removeQueueItem,
  resumeQueueItem,
  resumeTransfer,
  retryTransfer,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { queuePlan } from "../lib/queueControls";
import { pollActivityNow } from "../state/activity";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { useTransfers } from "../state/transfers";
import { Badge } from "./Badge";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";
import { ErrorCard } from "./ErrorCard";

/** Upload & Install: the queue's heading for this PS4, with what is in it and the presses for all
 *  of it. Nothing while there is nothing. */
export function QueueControls({ addr }: { addr: string }) {
  const tr = useTr();
  const queue = useInstallQueue((s) => s.queue);
  const refreshQueue = useInstallQueue((s) => s.refresh);
  const { state, refresh: refreshTransfers } = useTransfers(4000);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const { confirm, dialog } = useConfirm();
  const plan = queuePlan(queue, state.items, addr);
  const { running, waiting, failed, done } = plan.counts;
  const clearable = plan.removeItems.length + plan.cancelTransfers.length;
  if (running + waiting + failed + done === 0 && clearable === 0) return null;

  /** Every call is made, whatever one of them answers: an item may have ended meanwhile. */
  const press = async (what: string, calls: (() => Promise<unknown>)[]) => {
    logAction(`queue: ${what} (${calls.length})`);
    setBusy(true);
    setError(null);
    let first: unknown = null;
    for (const call of calls) {
      try {
        await call();
      } catch (e) {
        first ??= e;
      }
    }
    setError(first);
    setBusy(false);
    pollActivityNow();
    await Promise.all([refreshQueue(), refreshTransfers()]);
  };
  const each = (ids: string[], call: (id: string) => Promise<unknown>) => ids.map((id) => () => call(id));

  const clear = async () => {
    const yes = await confirm({
      title: tr("queue_clear_title"),
      body: tr("queue_clear_body", { count: clearable }),
      confirmLabel: tr("onps4_clear_all"),
      danger: true,
    });
    if (!yes) return;
    await press("clear", [
      ...each(plan.removeItems, (id) => removeQueueItem(id, true)),
      ...each(plan.cancelTransfers, (id) => cancelTransfer(id)),
    ]);
  };

  const pauses = [...each(plan.pauseItems, (id) => pauseQueueItem(id)), ...each(plan.pauseTransfers, (id) => pauseTransfer(id))];
  const resumes = [...each(plan.resumeItems, (id) => resumeQueueItem(id)), ...each(plan.resumeTransfers, (id) => resumeTransfer(id))];
  const retries = [...each(plan.retryItems, (id) => resumeQueueItem(id)), ...each(plan.retryTransfers, (id) => retryTransfer(id))];

  return (
    <section className="surface-panel flex flex-col gap-3 p-4" aria-label={tr("queue_title")} data-testid="queue-controls">
      {dialog}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex flex-wrap items-center gap-2 text-[0.9375rem] font-semibold tracking-[-0.01em]">
          {tr("queue_title")}
          {running > 0 && (
            <Badge tone="accent" variant="soft">
              {tr("queue_summary_running", { n: running })}
            </Badge>
          )}
          {waiting > 0 && <Badge variant="soft">{tr("queue_summary_waiting", { n: waiting })}</Badge>}
          {failed > 0 && (
            <Badge tone="bad" variant="soft">
              {tr("queue_summary_failed", { n: failed })}
            </Badge>
          )}
          {done > 0 && (
            <Badge tone="good" variant="soft">
              {tr("queue_summary_done", { n: done })}
            </Badge>
          )}
        </h2>
        <div className="flex flex-wrap items-center gap-2">
          {retries.length > 0 && (
            <Button size="sm" disabled={busy} leftIcon={<RotateCcw size={13} aria-hidden />} onClick={() => void press("retry failed", retries)}>
              {tr("queue_retry_failed")}
            </Button>
          )}
          {resumes.length > 0 && (
            <Button size="sm" variant="primary" disabled={busy} leftIcon={<Play size={13} aria-hidden />} onClick={() => void press("start", resumes)}>
              {tr("queue_start")}
            </Button>
          )}
          {pauses.length > 0 && (
            <Button size="sm" disabled={busy} leftIcon={<Square size={13} aria-hidden />} onClick={() => void press("stop", pauses)}>
              {tr("queue_stop")}
            </Button>
          )}
          {clearable > 0 && (
            <Button size="sm" variant="ghost" disabled={busy} leftIcon={<Trash2 size={13} aria-hidden />} onClick={() => void clear()}>
              {tr("onps4_clear_all")}
            </Button>
          )}
        </div>
      </div>
      {error !== null && <ErrorCard error={error} />}
    </section>
  );
}
