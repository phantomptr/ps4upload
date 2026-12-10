import { useCallback, useEffect, useState } from "react";
import { Layers, RefreshCw, Square } from "lucide-react";
import { EngineError, killProcess, listProcesses, needsNewerHelper, type Ps4Process } from "../../api/engine";
import { Button, Card, EmptyState, ErrorCard, SkeletonRows, useConfirm } from "../../components";
import { NexhenLine } from "../../components/NexhenLine";
import { logAction } from "../../lib/appLog";
import { errorText } from "../../lib/errorText";
import { guardKey, stopThenReload, stopWarningKeys } from "../../lib/processes";
import { errorWords, useActivity } from "../../state/activity";
import type { SavedConsole } from "../../state/consoles";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";

/** Payloads › On the PS4: the payloads that run in a process of their own, each with Stop, and
 *  nexHEN's start of the helper where nexHEN is set up. */
export default function OnPs4Panel({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(ps4.addr);
  const [procs, setProcs] = useState<Ps4Process[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [notice, setNotice] = useState<{ ok: boolean; text: string } | null>(null);
  const { confirm, dialog } = useConfirm();

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setProcs((await listProcesses(ps4.addr)).filter((p) => p.kind === "payload" || p.isSelf));
    } catch (e) {
      setError(e);
    } finally {
      setLoading(false);
    }
  }, [ps4.addr]);
  useEffect(() => {
    void load();
  }, [load]);

  const stop = async (p: Ps4Process) => {
    const ok = await confirm({
      title: tr("proc_stop_title", { name: p.name }),
      body: (
        <div className="flex flex-col gap-2">
          {stopWarningKeys(p).map((k) => (
            <p key={k}>{tr(k)}</p>
          ))}
        </div>
      ),
      details: [tr("proc_pid", { pid: p.pid })],
      danger: true,
      confirmLabel: tr("proc_stop"),
    });
    if (!ok) return;
    setNotice(null);
    logAction(`payloads: stop ${p.pid} (${p.name})`);
    const { start, finish } = useActivity.getState();
    const act = start("process_kill", p.name || String(p.pid), { addr: ps4.addr, detail: `pid ${p.pid}` });
    const out = await stopThenReload(
      () => killProcess(ps4.addr, p.pid, p.name),
      load,
      // Already gone is what was asked for.
      (e) => e instanceof EngineError && e.reason === "not_found",
    );
    if (out.kind === "failed") finish(act, "failed", { error: errorWords(out.error) });
    else finish(act, "done");
    setNotice(
      out.kind === "failed"
        ? { ok: false, text: errorText(tr, out.error) }
        : {
            ok: true,
            text: out.kind === "gone" ? tr("proc_already_gone", { name: p.name }) : tr("proc_stopped", { name: p.name, pid: p.pid }),
          },
    );
  };

  return (
    <>
      {dialog}
      <NexhenLine addr={ps4.addr} ready={light === "up"} />
      <Card
        title={tr("payloads_tab_running")}
        icon={Layers}
        actions={
          <Button
            variant="ghost"
            onClick={() => void load()}
            loading={loading}
            leftIcon={<RefreshCw className="h-4 w-4" aria-hidden />}
          >
            {tr("refresh")}
          </Button>
        }
      >
        <div className="flex flex-col gap-3" data-testid="payloads-running">
          {notice && (
            <p role="status" className={`error-text text-sm ${notice.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
              {notice.text}
            </p>
          )}
          {error !== null &&
            (needsNewerHelper(error) ? (
              <p className="text-sm text-[var(--color-muted)]">{tr("proc_unsupported")}</p>
            ) : (
              <ErrorCard error={error} onRetry={() => void load()} retrying={loading} />
            ))}
          {procs === null && error === null && (
            <div aria-busy="true">
              <SkeletonRows rows={2} rowClassName="h-10" />
            </div>
          )}
          {procs?.length === 0 && error === null && <EmptyState icon={Layers} title={tr("payloads_running_none")} />}
          {procs && procs.length > 0 && (
            <ul className="flex flex-col divide-y divide-[var(--color-border)]">
              {procs.map((p) => {
                const guard = guardKey(p);
                return (
                  <li key={p.pid} className="flex flex-wrap items-center gap-3 py-2">
                    <div className="min-w-0 flex-[1_1_12rem]">
                      <p className="truncate text-sm font-medium" dir="ltr">
                        {p.name || "?"}
                      </p>
                      <p className="text-xs text-[var(--color-muted)]">
                        {guard ? tr(guard) : tr("proc_memory", { mib: p.memoryMib.toFixed(1) })}
                      </p>
                    </div>
                    {!guard && (
                      <Button
                        variant="danger"
                        size="sm"
                        onClick={() => void stop(p)}
                        aria-label={tr("proc_stop_named", { name: p.name })}
                        leftIcon={<Square className="h-3.5 w-3.5" aria-hidden />}
                      >
                        {tr("proc_stop")}
                      </Button>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          <p className="text-xs text-[var(--color-muted)]">{tr("payloads_running_9090")}</p>
        </div>
      </Card>
    </>
  );
}
