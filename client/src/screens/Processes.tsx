import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { Lock, RefreshCw, Square } from "lucide-react";
import {
  EngineError,
  killProcess,
  listPorts,
  listProcesses,
  needsNewerHelper,
  type PortsInUse,
  type Ps4Process,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { Dialog } from "../components/Dialog";
import { Toggle } from "../components/Toggle";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { logAction } from "../lib/appLog";
import { errorText, needsConnection } from "../lib/errorText";
import { guardKey, stopThenReload, stopWarningKey, visibleProcesses, type ProcessSort } from "../lib/processes";
import { errorWords, useActivity } from "../state/activity";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** The PS4's processes (stop one, after a confirm) and the ports something on it holds. */
export default function Processes() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_processes")} description={tr("proc_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <ProcessList key={`p-${ps4.addr}`} ps4={ps4} />
          <PortList key={`n-${ps4.addr}`} ps4={ps4} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

type Failure = { text: string; connection: boolean };

function failure(tr: ReturnType<typeof useTr>, e: unknown): Failure {
  return { text: errorText(tr, e), connection: needsConnection(e) };
}

function FailureLine({ error }: { error: Failure }) {
  const tr = useTr();
  return (
    <div className="flex flex-col gap-2 text-sm">
      <p role="alert" className="error-text text-[var(--color-bad)]">
        {error.text}
      </p>
      {error.connection && (
        <Link to="/connection" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
          {tr("open_connection")}
        </Link>
      )}
    </div>
  );
}

function ProcessList({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const [procs, setProcs] = useState<Ps4Process[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<Failure | null>(null);
  const [unsupported, setUnsupported] = useState(false);
  const [showSystem, setShowSystem] = useState(false);
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState<ProcessSort>("memory");
  const [ask, setAsk] = useState<Ps4Process | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setProcs(await listProcesses(ps4.addr));
    } catch (e) {
      if (needsNewerHelper(e)) setUnsupported(true);
      else setError(failure(tr, e));
    } finally {
      setLoading(false);
    }
  }, [ps4.addr, tr]);

  useEffect(() => {
    void load();
  }, [load]);

  const stop = async (p: Ps4Process) => {
    setAsk(null);
    setNotice(null);
    logAction(`processes: stop ${p.pid} (${p.name})`);
    const { start, finish } = useActivity.getState();
    const act = start("process_kill", p.name || String(p.pid), { addr: ps4.addr, detail: `pid ${p.pid}` });
    // The list reloads first (which clears its own error), then the stop's outcome is shown: a
    // failed stop used to be wiped by that reload.
    const out = await stopThenReload(
      () => killProcess(ps4.addr, p.pid, p.name),
      load,
      // Already gone is what was asked for.
      (e) => e instanceof EngineError && e.reason === "not_found",
    );
    if (out.kind === "failed") {
      finish(act, "failed", { error: errorWords(out.error) });
      setError(failure(tr, out.error));
    } else {
      finish(act, "done");
      setNotice(
        out.kind === "gone"
          ? tr("proc_already_gone", { name: p.name })
          : tr("proc_stopped", { name: p.name, pid: p.pid }),
      );
    }
  };

  const shown = procs ? visibleProcesses(procs, { showSystem, filter, sort }) : [];
  const hidden = procs ? procs.length - visibleProcesses(procs, { showSystem: true, filter, sort }).length : 0;

  return (
    <Card
      title={tr("proc_title")}
      actions={
        <Button variant="ghost" onClick={() => void load()} disabled={loading}>
          <RefreshCw className="h-4 w-4" aria-hidden />
          {tr("refresh")}
        </Button>
      }
    >
      {unsupported ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("proc_unsupported")}</p>
      ) : (
        <div className="flex flex-col gap-3">
          <div className="grid gap-3 sm:grid-cols-[1fr_auto]">
            <input
              className={fieldClass}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder={tr("proc_filter_placeholder")}
              aria-label={tr("proc_filter_placeholder")}
            />
            <select
              className={fieldClass}
              value={sort}
              onChange={(e) => setSort(e.target.value as ProcessSort)}
              aria-label={tr("proc_sort")}
            >
              <option value="memory">{tr("proc_sort_memory")}</option>
              <option value="name">{tr("proc_sort_name")}</option>
              <option value="pid">{tr("proc_sort_pid")}</option>
            </select>
          </div>
          <Toggle checked={showSystem} onChange={setShowSystem} label={tr("proc_show_system")} hint={tr("proc_show_system_hint")} />
          {notice && <p className="text-sm text-[var(--color-good)]">{notice}</p>}
          {error && <FailureLine error={error} />}
          {procs === null && !error ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("checking")}</p>
          ) : procs !== null && shown.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("proc_none")}</p>
          ) : (
            <ul className="flex flex-col divide-y divide-[var(--color-border)]">
              {shown.map((p) => (
                <ProcessRow key={p.pid} p={p} onStop={() => setAsk(p)} />
              ))}
            </ul>
          )}
          {procs !== null && hidden > 0 && (
            <p className="text-xs text-[var(--color-muted)]">{tr("proc_filtered", { n: hidden })}</p>
          )}
        </div>
      )}
      {ask && (
        <Dialog title={tr("proc_stop_title", { name: ask.name })} onClose={() => setAsk(null)}>
          <p className="text-sm">{tr(stopWarningKey(ask))}</p>
          <p className="mt-2 text-xs text-[var(--color-muted)]" dir="ltr">
            {tr("proc_pid", { pid: ask.pid })}
            {ask.titleId ? ` · ${ask.titleId}` : ""}
          </p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setAsk(null)}>{tr("cancel")}</Button>
            <Button variant="danger" onClick={() => void stop(ask)}>
              {tr("proc_stop")}
            </Button>
          </div>
        </Dialog>
      )}
    </Card>
  );
}

function ProcessRow({ p, onStop }: { p: Ps4Process; onStop: () => void }) {
  const tr = useTr();
  const guard = guardKey(p);
  return (
    <li className="flex flex-wrap items-center gap-3 py-2">
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium" dir="ltr">
          <span>{p.name || "?"}</span>
          {p.titleId && <span className="ms-2 text-xs text-[var(--color-muted)]">{p.titleId}</span>}
        </p>
        <p className="text-xs text-[var(--color-muted)]">
          {tr(`proc_kind_${p.kind}`)} · {tr("proc_pid", { pid: p.pid })} ·{" "}
          {tr("proc_memory", { mib: p.memoryMib.toFixed(1) })} · {tr("proc_threads", { n: p.threads })}
        </p>
      </div>
      {guard ? (
        <span className="flex items-center gap-1 text-xs text-[var(--color-muted)]" title={tr(guard)}>
          <Lock className="h-3.5 w-3.5" aria-hidden />
          {tr(guard)}
        </span>
      ) : (
        <Button variant="danger" onClick={onStop} aria-label={tr("proc_stop_named", { name: p.name })}>
          <Square className="h-4 w-4" aria-hidden />
          {tr("proc_stop")}
        </Button>
      )}
    </li>
  );
}

function PortList({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const [ports, setPorts] = useState<PortsInUse | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<Failure | null>(null);
  const [unsupported, setUnsupported] = useState(false);

  const scan = async () => {
    setBusy(true);
    setError(null);
    try {
      setPorts(await listPorts(ps4.addr));
    } catch (e) {
      if (needsNewerHelper(e)) setUnsupported(true);
      else setError(failure(tr, e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      title={tr("ports_title")}
      actions={
        <Button onClick={() => void scan()} disabled={busy || unsupported}>
          <RefreshCw className={`h-4 w-4 ${busy ? "animate-spin" : ""}`} aria-hidden />
          {busy ? tr("ports_scanning") : tr("ports_scan")}
        </Button>
      }
    >
      <div className="flex flex-col gap-3 text-sm">
        <p className="text-[var(--color-muted)]">{tr("ports_hint")}</p>
        {unsupported && <p className="text-[var(--color-muted)]">{tr("proc_unsupported")}</p>}
        {error && <FailureLine error={error} />}
        {ports && ports.ports.length === 0 && <p className="text-[var(--color-muted)]">{tr("ports_none")}</p>}
        {ports && ports.ports.length > 0 && (
          <ul className="flex flex-wrap gap-2" dir="ltr">
            {ports.ports.map((p) => (
              <li
                key={`${p.proto}-${p.port}`}
                className="rounded-[var(--radius-control)] bg-[var(--color-surface-3)] px-2 py-1 font-mono text-xs"
              >
                {p.port}/{p.proto}
              </li>
            ))}
          </ul>
        )}
        {ports && ports.checked.length > 0 && (
          <p className="text-xs text-[var(--color-muted)]">
            {tr("ports_checked")} <span dir="ltr">{ports.checked.join(", ")}</span>
          </p>
        )}
      </div>
    </Card>
  );
}
