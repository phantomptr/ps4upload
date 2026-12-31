import { useEffect, useMemo, useRef, useState } from "react";
import { useSearchParams } from "react-router";
import { FileX, FolderX, Loader2, PackageX, Search, Sparkles, Square, SquareCheck, Trash2, Wand2 } from "lucide-react";
import {
  cancelCleanupScan,
  cleanupScanStatus,
  deleteLeftovers,
  startCleanupScan,
  pathGone,
  waitForJob,
  type CleanupItem,
  type CleanupKind,
  type CleanupScan,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { EmptyState, ErrorCard, OpenConnectionLink } from "../components";
import { Dialog } from "../components/Dialog";
import { GameUpdates } from "../components/GameUpdates";
import { SpacePlanner } from "../components/SpacePlanner";
import { NotPlayedCard } from "../components/NotPlayedCard";
import { HeldSpaceCard } from "../components/HeldSpaceCard";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { ProgressBar } from "../components/ProgressBar";
import { logAction } from "../lib/appLog";
import { groupLeftovers, leafName, pickedTotal, withoutPaths } from "../lib/cleanup";
import { partialKey } from "../lib/diskUsage";
import { errorText, failedWith, needsConnection } from "../lib/errorText";
import { formatBytes, percent } from "../lib/format";
import { useActivity } from "../state/activity";
import { useLangStore, useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { formatDate, formatNumber } from "../lib/formatDate";

const POLL_MS = 800;

const KIND_KEYS: Record<CleanupKind, { title: string; hint: string }> = {
  package: { title: "cleanup_kind_package", hint: "cleanup_kind_package_hint" },
  partial: { title: "cleanup_kind_partial", hint: "cleanup_kind_partial_hint" },
  empty_folder: { title: "cleanup_kind_empty_folder", hint: "cleanup_kind_empty_folder_hint" },
};

const KIND_ICONS = { package: PackageX, partial: FileX, empty_folder: FolderX } as const;

interface Removal {
  done: number;
  total: number;
  finished: boolean;
  /** Freed so far. */
  bytes: number;
  error?: string;
}

export default function Cleanup() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      {ps4 ? (
        <>
          <Leftovers key={ps4.addr} addr={ps4.addr} />
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
        </>
      ) : (
        <>
          <PageHeader title={tr("nav_cleanup")} description={tr("cleanup_intro")} />
          <NeedConsole />
        </>
      )}
    </div>
  );
}

/** How many leftovers one request deletes. */
const DELETE_AT_ONCE = 20;

function Leftovers({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [scan, setScan] = useState<CleanupScan | null>(null);
  const [items, setItems] = useState<CleanupItem[]>([]);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [error, setError] = useState<{ error: unknown; connection: boolean } | null>(null);
  const [starting, setStarting] = useState(false);
  const [ask, setAsk] = useState(false);
  const [removal, setRemoval] = useState<Removal | null>(null);

  // Looked for with the leftovers: the updates of installed games.
  const [looks, setLooks] = useState(0);
  const [updates, setUpdates] = useState(0);
  // Make room (?plan=1, with the size a refused install needs in `need`).
  const [params, setParams] = useSearchParams();
  const planning = params.get("plan") === "1";
  const need = Number(params.get("need") ?? "") || 0;
  const plan = (on: boolean) =>
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("need");
        if (on) q.set("plan", "1");
        else q.delete("plan");
        return q;
      },
      { replace: true },
    );

  const running = scan?.state === "running";
  const removing = !!removal && !removal.finished;

  // Follow a running scan until it ends.
  useEffect(() => {
    if (!scan || scan.state !== "running") return;
    let live = true;
    const timer = setTimeout(() => {
      cleanupScanStatus(scan.id, { quiet: true })
        .then((s) => {
          if (!live) return;
          setScan(s);
          if (s.items) setItems(s.items);
        })
        .catch((e: unknown) => {
          if (!live) return;
          setScan((s) => (s ? { ...s, state: "failed" } : s));
          setError({ error: e, connection: needsConnection(e) });
        });
    }, POLL_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [scan]);

  const look = async () => {
    setStarting(true);
    setError(null);
    setItems([]);
    setPicked(new Set());
    setRemoval(null);
    setUpdates(0);
    setLooks((n) => n + 1);
    logAction("cleanup: scan");
    try {
      const s = await startCleanupScan(addr);
      setScan(s);
      if (s.items) setItems(s.items);
    } catch (e) {
      setError({ error: e, connection: needsConnection(e) });
    } finally {
      setStarting(false);
    }
  };

  const stop = async () => {
    if (!scan) return;
    try {
      const s = await cancelCleanupScan(scan.id);
      setScan(s);
      if (s.items) setItems(s.items);
    } catch (e) {
      setError({ error: e, connection: needsConnection(e) });
    }
  };

  // A plan needs the list: opened without one, it is read.
  const lookRef = useRef(look);
  useEffect(() => {
    lookRef.current = look;
  });
  const scanned = scan !== null;
  useEffect(() => {
    if (planning && !scanned) void lookRef.current();
  }, [planning, scanned]);

  const groups = useMemo(() => groupLeftovers(items), [items]);
  const total = pickedTotal(items, picked);
  const toggle = (path: string) =>
    setPicked((s) => {
      const next = new Set(s);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  const toggleGroup = (of: CleanupItem[], on: boolean) =>
    setPicked((s) => {
      const next = new Set(s);
      for (const i of of) {
        if (on) next.add(i.path);
        else next.delete(i.path);
      }
      return next;
    });

  const remove = async () => {
    setAsk(false);
    const chosen = items.filter((i) => picked.has(i.path));
    if (!chosen.length) return;
    const size = new Map(chosen.map((i) => [i.path, i.size]));
    logAction(`cleanup: delete ${chosen.length}`);
    const { start, finish } = useActivity.getState();
    const act = start("delete", tr("cleanup_activity_label", { n: chosen.length }), {
      addr,
      detail: "/data",
      totalBytes: total.bytes,
    });
    setRemoval({ done: 0, total: chosen.length, finished: false, bytes: 0 });
    const deleted: string[] = [];
    let freed = 0;
    let failure: string | undefined;
    /** What the PS4 could not delete, each in its words. */
    const failed: string[] = [];
    try {
      // A few at a time: the PS4 keeps only so many jobs, and the engine looks again before each
      // whether something needs the file.
      let left = chosen.map((i) => i.path);
      let notAllowed = 0;
      let inUse = 0;
      while (left.length) {
        const now = left.slice(0, DELETE_AT_ONCE);
        const r = await deleteLeftovers(addr, now);
        const later = r.refused.filter((x) => x.reason === "later").map((x) => x.path);
        // The PS4 took none of them: its other work fills it.
        if (later.length === now.length) {
          failure = tr("err_busy");
          break;
        }
        left = [...later, ...left.slice(DELETE_AT_ONCE)];
        const refused = r.refused.filter((x) => x.reason !== "later");
        notAllowed += refused.filter((x) => x.reason === "not_allowed").length;
        inUse += refused.filter((x) => x.reason !== "not_allowed").length;
        if (inUse) failure = tr("cleanup_refused_used", { n: inUse });
        if (notAllowed) failure = tr("cleanup_refused", { n: notAllowed });
        for (const j of r.jobs) {
          const job = await waitForJob(addr, j.job);
          const over = job === "gone" ? await pathGone(addr, j.path) : job.state === "done";
          if (!over) {
            const why = job === "gone" ? tr("err_job_unknown") : job.error;
            // The others were asked for already and go on there: they are followed all the same.
            failed.push(failedWith(tr, "cleanup_delete_failed_name", why, { name: leafName(j.path) }));
            continue;
          }
          deleted.push(j.path);
          freed += size.get(j.path) ?? 0;
          const progress = { done: deleted.length, bytes: freed };
          setRemoval((x) => (x ? { ...x, ...progress } : x));
        }
      }
    } catch (e) {
      failure = errorText(tr, e);
    }
    if (failed.length) failure = [...failed, ...(failure ? [failure] : [])].join("\n");
    finish(act, failure ? "failed" : "done", failure ? { error: failure, bytes: freed } : { bytes: freed });
    const gone = new Set(deleted);
    setItems((list) => withoutPaths(list, gone));
    setPicked((s) => new Set([...s].filter((p) => !gone.has(p))));
    setRemoval((x) => (x ? { ...x, finished: true, error: failure } : x));
  };

  const dateFmt = (mtime: number) => {
    if (!mtime) return "";
    return formatDate(mtime * 1000, "date", lang);
  };

  const partial = partialKey(scan?.partial);
  const done = scan && !running && scan.state !== "failed";

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title={tr("nav_cleanup")}
        description={tr("cleanup_intro")}
        right={
          running ? (
            <Button onClick={() => void stop()}>
              <Square className="h-4 w-4" aria-hidden />
              {tr("du_stop")}
            </Button>
          ) : (
            <div className="flex flex-wrap items-center gap-2">
              {!planning && (
                <Button onClick={() => plan(true)} disabled={removing}>
                  <Wand2 className="h-4 w-4" aria-hidden />
                  {tr("cleanup_plan_open")}
                </Button>
              )}
              <Button variant="primary" onClick={() => void look()} disabled={starting || removing}>
                {starting ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Search className="h-4 w-4" aria-hidden />}
                {tr(scan ? "cleanup_look_again" : "cleanup_look")}
              </Button>
            </div>
          )
        }
      />
      {planning ? (
        <SpacePlanner
          addr={addr}
          leftovers={scan && !running ? items : null}
          neededBytes={need}
          onClose={() => plan(false)}
          onRan={() => void look()}
        />
      ) : (
        <NotPlayedCard addr={addr} />
      )}
      <Card>
        {total.count > 0 && (
          <div className="mb-3 flex flex-wrap items-center gap-2">
            <Button variant="danger" disabled={running || removing} onClick={() => setAsk(true)}>
              <Trash2 className="h-4 w-4" aria-hidden />
              {tr("cleanup_delete_picked", { n: total.count, size: formatBytes(total.bytes) })}
            </Button>
          </div>
        )}
        <p className="text-xs text-[var(--color-muted)]">{tr("cleanup_hint")} {tr("cleanup_hint_more")}</p>
        {running && scan && (
          <div className="mt-3 flex flex-col gap-2 text-sm">
            <p className="text-[var(--color-muted)]">
              {tr("cleanup_looking", { dirs: formatNumber(scan.dirsScanned), files: formatNumber(scan.files) })}
            </p>
            <ProgressBar value={null} label={tr("cleanup_looking_label")} />
          </div>
        )}
        {scan?.state === "failed" && scan.error && (
          <div className="mt-3">
            <ErrorCard
              title={tr("err_request_failed")}
              detail={tr("err_details", { details: scan.error })}
              onRetry={() => void look()}
              retrying={starting}
            />
          </div>
        )}
        {partial && <p className="mt-3 text-sm text-[var(--color-warn)]">{tr(partial)}</p>}
        {error && (
          <div className="mt-3">
            <ErrorCard
              error={error.error}
              onRetry={running ? undefined : () => void look()}
              retrying={starting}
              action={error.connection ? <OpenConnectionLink /> : undefined}
            />
          </div>
        )}
      </Card>

      {removal && (
        <Card>
          <div className="flex flex-col gap-2 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="font-medium">
                {removal.finished
                  ? tr("cleanup_removed", { n: removal.done, size: formatBytes(removal.bytes) })
                  : tr("cleanup_removing", { done: removal.done, total: removal.total })}
              </p>
              {removal.finished && (
                <Button variant="ghost" onClick={() => setRemoval(null)}>
                  {tr("dismiss")}
                </Button>
              )}
            </div>
            {removal.error ? (
              <p role="alert" className="error-text text-[var(--color-bad)]">
                {removal.error}
              </p>
            ) : (
              <ProgressBar
                label={tr("captures_progress")}
                value={removal.finished ? 100 : percent(removal.done, removal.total)}
                tone={removal.finished ? "good" : "accent"}
              />
            )}
          </div>
        </Card>
      )}

      {done && groups.length === 0 && updates === 0 && <EmptyState icon={Sparkles} title={tr("cleanup_nothing")} />}
      {!scan && !error && <EmptyState icon={Search} title={tr("cleanup_before", { button: tr("cleanup_look") })} />}

      <GameUpdates addr={addr} look={looks} onFound={setUpdates} />

      <HeldSpaceCard addr={addr} />

      {groups.map((g) => {
        const keys = KIND_KEYS[g.kind];
        const Icon = KIND_ICONS[g.kind];
        const all = g.items.every((i) => picked.has(i.path));
        return (
          <section key={g.kind} className="surface-panel overflow-hidden" aria-label={tr(keys.title)}>
            <header className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--color-border)] p-3 sm:p-4">
              <div className="min-w-0">
                <h2 className="flex items-center gap-2 text-base font-semibold">
                  <Icon className="h-4 w-4" aria-hidden />
                  {tr(keys.title)}
                  <span className="text-sm font-normal text-[var(--color-muted)]">
                    {g.kind === "empty_folder"
                      ? formatNumber(g.items.length)
                      : `${formatNumber(g.items.length)} · ${formatBytes(g.bytes)}`}
                  </span>
                </h2>
                <p className="mt-0.5 text-xs text-[var(--color-muted)]">{tr(keys.hint)}</p>
              </div>
              <Button variant="ghost" disabled={removing} onClick={() => toggleGroup(g.items, !all)}>
                {all ? <SquareCheck className="h-4 w-4" aria-hidden /> : <Square className="h-4 w-4" aria-hidden />}
                {tr(all ? "captures_select_none" : "captures_select_all")}
              </Button>
            </header>
            <ul className="divide-y divide-[var(--color-border)]">
              {g.items.map((i) => (
                <li key={i.path}>
                  <label className="flex cursor-pointer items-center gap-3 px-3 py-2 sm:px-4">
                    <input
                      type="checkbox"
                      className="h-4 w-4 shrink-0 accent-[var(--color-accent)]"
                      checked={picked.has(i.path)}
                      disabled={removing}
                      onChange={() => toggle(i.path)}
                    />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-sm font-medium" dir="auto">
                        {leafName(i.path)}
                      </span>
                      <span className="block truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                        {i.path}
                      </span>
                    </span>
                    <span className="shrink-0 text-end text-sm tabular-nums">
                      {g.kind !== "empty_folder" && formatBytes(i.size)}
                      <span className="block text-xs text-[var(--color-muted)]">{dateFmt(i.mtime)}</span>
                    </span>
                  </label>
                </li>
              ))}
            </ul>
          </section>
        );
      })}

      {ask && (
        <Dialog title={tr("cleanup_confirm_title", { n: total.count })} onClose={() => setAsk(false)}>
          <p className="text-sm">{tr("cleanup_confirm", { n: total.count, size: formatBytes(total.bytes) })}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setAsk(false)}>{tr("cancel")}</Button>
            <Button variant="danger" onClick={() => void remove()}>
              {tr("delete")}
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
