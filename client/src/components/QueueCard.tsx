import { useState } from "react";
import { ArrowUp, Loader2, Pause, Play, Trash2 } from "lucide-react";
import { moveQueueItem, pauseQueueItem, removeQueueItem, resumeQueueItem, type QueueItem } from "../api/engine";
import { Button } from "./Button";
import { Card, StatusDot } from "./Card";
import { errorText, explainReason } from "../lib/errorText";
import { queueProblem } from "../lib/install";
import { queueRows, type QueueRow } from "../lib/queue";
import { useConsolesStore } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";

const STATUS_KEY: Record<QueueItem["status"], string> = {
  queued: "transfer_queued",
  running: "queue_status_running",
  paused: "transfer_paused",
  done: "transfer_done",
  failed: "transfer_failed",
  cancelled: "transfer_cancelled",
  interrupted: "queue_status_interrupted",
};

const WAITING_KEY: Record<string, string> = {
  console: "queue_waiting_console",
  other_work: "queue_waiting_other_work",
  settle: "queue_waiting_settle",
};

/** Why an item ended badly, as its own list says it (the engine's text is for its log). */
function problemWords(tr: ReturnType<typeof useTr>, item: QueueItem): string {
  const p = item.kind === "install" ? queueProblem(item) : explainReason(item.code, item.error ?? "");
  if (!p) return item.error ?? "";
  const also = "also" in p && p.also ? ` ${tr(p.also)}` : "";
  return `${tr(p.key, p.params)}${also}${p.details ? `\n${tr("err_details", { details: p.details })}` : ""}`;
}

/** The engine's queue: what waits or runs on each PS4 (uploads and installs), shared by every app
 *  and assistant using this engine. Shown only when it holds something. */
export function QueueCard() {
  const tr = useTr();
  const queue = useInstallQueue((s) => s.queue);
  const consolesState = useInstallQueue((s) => s.queueConsoles);
  const refresh = useInstallQueue((s) => s.refresh);
  const consoles = useConsolesStore((s) => s.consoles);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const rows = queueRows(queue);
  if (rows.length === 0) return null;

  const press = async (id: string, job: () => Promise<void>) => {
    setBusy(id);
    setError(null);
    try {
      await job();
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(null);
      await refresh();
    }
  };
  const name = (row: QueueRow) =>
    consoles.find((c) => c.addr === row.item.addr)?.name || row.item.addr || tr("ps4_default_name");
  const waiting = (row: QueueRow) => {
    const why = consolesState.find((c) => c.console === row.item.console)?.waitingFor;
    return row.item.status === "queued" && row.first && why ? WAITING_KEY[why] : null;
  };

  return (
    <Card title={tr("queue_title")}>
      <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("queue_intro")}</p>
      <ul className="flex flex-col gap-2">
        {rows.map((row) => {
          const { item } = row;
          const why = waiting(row);
          return (
            <li key={item.id} className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2">
              <div className="min-w-0 flex-[1_1_12rem]">
                <p className="truncate text-sm font-medium" dir="auto">
                  {item.label}
                </p>
                <p className="flex flex-wrap items-center gap-x-2 text-xs text-[var(--color-muted)]">
                  <StatusDot
                    tone={item.status === "running" ? "warn" : item.status === "failed" || item.status === "interrupted" ? "bad" : "idle"}
                    label={tr(STATUS_KEY[item.status])}
                  />
                  <span>{tr(item.kind === "install" ? "queue_kind_install" : "queue_kind_upload")}</span>
                  <span>{tr("transfer_to", { name: name(row) })}</span>
                  {why && <span>{tr(why)}</span>}
                </p>
                {item.error && (item.status === "failed" || item.status === "interrupted") && (
                  <p className="error-text text-xs text-[var(--color-bad)]">{problemWords(tr, item)}</p>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-1">
                {busy === item.id && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
                {row.canMoveUp && (
                  <Button
                    variant="ghost"
                    disabled={!!busy}
                    onClick={() => void press(item.id, () => moveQueueItem(item.id, (item.position ?? 1) - 1))}
                    aria-label={tr("queue_move_up_name", { name: item.label })}
                    title={tr("queue_move_up")}
                  >
                    <ArrowUp className="h-4 w-4" aria-hidden />
                  </Button>
                )}
                {row.canPause && (
                  <Button variant="ghost" disabled={!!busy} onClick={() => void press(item.id, () => pauseQueueItem(item.id))}>
                    <Pause className="h-4 w-4" aria-hidden />
                    {tr("transfer_pause")}
                  </Button>
                )}
                {row.canResume && (
                  <Button variant="ghost" disabled={!!busy} onClick={() => void press(item.id, () => resumeQueueItem(item.id))}>
                    <Play className="h-4 w-4" aria-hidden />
                    {tr("transfer_resume")}
                  </Button>
                )}
                {row.canRemove && (
                  <Button
                    variant="ghost"
                    disabled={!!busy}
                    onClick={() => void press(item.id, () => removeQueueItem(item.id))}
                    aria-label={tr("queue_remove_name", { name: item.label })}
                  >
                    <Trash2 className="h-4 w-4" aria-hidden />
                    {tr("remove")}
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {error && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </Card>
  );
}
