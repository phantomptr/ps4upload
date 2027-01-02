import { useCallback, useEffect, useRef, useState } from "react";
import { Archive, AlertTriangle, Clock, HardDrive, Plus, RefreshCw, RotateCcw, Trash2 } from "lucide-react";
import {
  deleteSnapshot,
  listSnapshots,
  makeSnapshot,
  restoreSnapshot,
  type Snapshot,
  type SnapshotResult,
} from "../../api/engine";
import { ActionFailed, Badge, Button, Callout, Card, EmptyState, ErrorCard, Input, Spinner, useConfirm, type FailedAction } from "../../components";
import { formatBytes } from "../../lib/format";
import { formatDate } from "../../lib/formatDate";
import { normalize } from "../../lib/ps4Path";
import { track } from "../../state/activity";
import { useLangStore, useTr } from "../../state/lang";
import {
  SNAPSHOT_MAX_DEPTH,
  SNAPSHOT_NAME_MAX,
  SNAPSHOTS_KEPT_PER_NAME,
  snapshotName,
  snapshotNames,
  validSnapshotName,
} from "./snapshotNames";

/** Things people want a copy of. Only what a restore can put back: nothing of the system's. */
const PRESETS = [
  { path: "/data/GoldHEN/cheats", key: "snap_preset_cheats" },
  { path: "/data/GoldHEN/patches", key: "snap_preset_patches" },
] as const;

/** What Files asked to snapshot (this folder, a row, a selection). A new `n` fills the form again. */
export interface SnapshotPrefill {
  n: number;
  paths: string[];
}

/** Console snapshots: files and folders copied into a snapshot kept on the PS4 itself, and put
 *  back later. Several items make one snapshot each. */
export function SnapshotsPanel({ addr, prefill }: { addr: string; prefill: SnapshotPrefill | null }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const when = (ts: number) => formatDate(ts * 1000, "datetime", lang);
  const { confirm, dialog } = useConfirm();
  const one = prefill?.paths.length === 1 ? prefill.paths[0] : "";
  const [entries, setEntries] = useState<Snapshot[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [failed, setFailed] = useState<FailedAction | null>(null);
  const [path, setPath] = useState(one);
  const [tag, setTag] = useState(one ? snapshotName(one) : "");
  // Once the person names it, the name is theirs.
  const [tagTouched, setTagTouched] = useState(false);
  const [batch, setBatch] = useState<string[]>(prefill && prefill.paths.length > 1 ? prefill.paths : []);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ text: string; warn: boolean } | null>(null);
  const seq = useRef(0);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);

  const refresh = useCallback(async () => {
    const id = ++seq.current;
    setLoading(true);
    setError(null);
    try {
      const list = await listSnapshots(addr);
      if (!here.current || id !== seq.current) return;
      setEntries(list);
    } catch (e) {
      if (here.current && id === seq.current) setError(e);
    } finally {
      if (here.current && id === seq.current) setLoading(false);
    }
  }, [addr]);
  useEffect(() => {
    void refresh();
  }, [refresh]);

  // A new request from Files fills the form again; a snapshot being made goes on.
  const [filled, setFilled] = useState(prefill?.n);
  if (prefill && prefill.n !== filled) {
    setFilled(prefill.n);
    setTagTouched(false);
    setSaid(null);
    setBatch(prefill.paths.length > 1 ? prefill.paths : []);
    setPath(one);
    setTag(one ? snapshotName(one) : "");
  }

  /** One thing at a time; what went wrong is said, with the words of the button pressed. */
  const run = async (action: string, job: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setSaid(null);
    setFailed(null);
    try {
      await job();
    } catch (e) {
      // Said even when the screen was left meanwhile: it is kept, and shows again as it is.
      setFailed({ action, error: e });
    } finally {
      setBusy(false);
      if (here.current) void refresh();
    }
  };

  const make = (name: string, from: string) =>
    track("snapshot", name, { addr, detail: from }, () => makeSnapshot(addr, name, from));

  const made = (text: string, missed: number) =>
    setSaid({ text: missed > 0 ? `${text} ${tr("snap_failed", { count: missed })}` : text, warn: missed > 0 });

  const createOne = () =>
    run(tr("snap_create"), async () => {
      const r = await make(tag.trim(), normalize(path.trim()));
      made(tr("snap_ok", { files: r.files, bytes: formatBytes(r.bytes) }), r.missed);
      setTag("");
      setPath("");
      setTagTouched(false);
    });

  const createBatch = () =>
    run(tr("snap_batch_create", { count: batch.length }), async () => {
      const names = snapshotNames(batch);
      const sum: SnapshotResult = { files: 0, bytes: 0, missed: 0 };
      let done = 0;
      try {
        for (const p of batch) {
          const r = await make(names[done], p);
          sum.files += r.files;
          sum.bytes += r.bytes;
          sum.missed += r.missed;
          done += 1;
        }
      } finally {
        // The ones made drop off the list, so a retry makes only the rest.
        setBatch(batch.slice(done));
        if (done > 0)
          made(tr("snap_batch_ok", { count: done, files: sum.files, bytes: formatBytes(sum.bytes) }), sum.missed);
      }
    });

  const restore = async (s: Snapshot) => {
    const yes = await confirm({
      title: tr("snap_restore_title"),
      body: tr("snap_restore_msg", { tag: s.tag, ts: when(s.timestamp) }),
      confirmLabel: tr("snap_restore"),
      danger: true,
    });
    if (!yes) return;
    await run(tr("snap_restore"), async () => {
      const r = await track("snapshot_restore", s.tag, { addr }, () => restoreSnapshot(addr, s));
      setSaid(
        r.missed > 0
          ? { text: tr("snap_restore_partial", { count: r.files, missed: r.missed }), warn: true }
          : { text: tr("snap_restore_ok", { count: r.files }), warn: false },
      );
    });
  };

  const remove = async (s: Snapshot) => {
    const yes = await confirm({
      title: tr("snap_delete_title"),
      body: tr("snap_delete_msg", { tag: s.tag, ts: when(s.timestamp) }),
      confirmLabel: tr("delete"),
      danger: true,
    });
    if (!yes) return;
    await run(tr("delete"), async () => {
      await deleteSnapshot(addr, s);
      setSaid({ text: tr("snap_delete_ok"), warn: false });
    });
  };

  const canMake = !busy && path.trim().startsWith("/") && validSnapshotName(tag.trim());

  return (
    <div className="flex min-w-0 flex-col gap-4">
      {dialog}
      {failed && <ActionFailed failed={failed} onDismiss={() => setFailed(null)} />}
      {error !== null && <ErrorCard error={error} onRetry={() => void refresh()} retrying={loading} />}
      {said && (
        <Callout tone={said.warn ? "warn" : "success"} title={said.text} onDismiss={() => setSaid(null)} />
      )}

      <Card title={tr("snap_new")} icon={Plus}>
        <div className="flex flex-col gap-4">
          <p className="text-sm text-[var(--color-muted)]">{tr("snap_explain")}</p>
          <div className="flex flex-wrap gap-2">
            {PRESETS.map((p) => (
              <button
                key={p.path}
                type="button"
                title={p.path}
                aria-pressed={batch.length === 0 && path === p.path}
                className="chip min-h-8 px-3.5 text-xs max-md:min-h-11"
                onClick={() => {
                  setBatch([]);
                  setPath(p.path);
                  setTag(snapshotName(p.path));
                  setTagTouched(false);
                }}
              >
                {tr(p.key)}
              </button>
            ))}
          </div>
          {batch.length > 0 ? (
            <div className="flex flex-col gap-3" data-testid="snapshot-batch">
              <p className="text-sm">{tr("snap_batch", { count: batch.length })}</p>
              <ul className="max-h-40 space-y-0.5 overflow-y-auto font-mono text-xs text-[var(--color-muted)]">
                {batch.map((p) => (
                  <li key={p} className="truncate" title={p} dir="ltr">
                    {p}
                  </li>
                ))}
              </ul>
              <div className="flex flex-wrap gap-2">
                <Button size="sm" loading={busy} leftIcon={<Archive size={16} aria-hidden />} onClick={() => void createBatch()}>
                  {tr("snap_batch_create", { count: batch.length })}
                </Button>
                <Button variant="ghost" size="sm" disabled={busy} onClick={() => setBatch([])}>
                  {tr("cancel")}
                </Button>
              </div>
            </div>
          ) : (
            <form
              className="flex flex-col gap-3"
              onSubmit={(e) => {
                e.preventDefault();
                if (canMake) void createOne();
              }}
            >
              <Input
                label={tr("snap_path")}
                value={path}
                onChange={(e) => {
                  const v = e.target.value;
                  setPath(v);
                  if (!tagTouched) setTag(v.trim() ? snapshotName(v.trim()) : "");
                }}
                placeholder="/data/GoldHEN/cheats"
                className="font-mono"
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
                dir="ltr"
              />
              <Input
                label={tr("snap_tag")}
                value={tag}
                onChange={(e) => {
                  setTagTouched(true);
                  setTag(e.target.value);
                }}
                maxLength={SNAPSHOT_NAME_MAX}
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
                dir="ltr"
              />
              <div>
                <Button type="submit" size="sm" disabled={!canMake} loading={busy} leftIcon={<Archive size={16} aria-hidden />}>
                  {tr("snap_create")}
                </Button>
              </div>
            </form>
          )}
        </div>
      </Card>

      <Card
        title={tr("snap_list")}
        icon={Clock}
        actions={
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            loading={loading}
            leftIcon={<RefreshCw size={16} aria-hidden />}
            aria-label={tr("refresh")}
            title={tr("refresh")}
            onClick={() => void refresh()}
          />
        }
      >
        {entries === null ? (
          loading && <Spinner size={16} />
        ) : entries.length === 0 ? (
          <EmptyState icon={Archive} title={tr("snap_empty")} body={tr("snap_empty_hint")} />
        ) : (
          <ul className="flex flex-col gap-2">
            {entries.map((s) => (
              <li
                key={`${s.tag}-${s.timestamp}`}
                className="flex items-center justify-between gap-2 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface-2)] px-3 py-2.5"
                data-testid="snapshot-row"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="badge badge-sm" dir="ltr">
                      {s.tag}
                    </span>
                    <span className="text-xs text-[var(--color-muted)]">{when(s.timestamp)}</span>
                    {s.partial && <Badge tone="warn">{tr("saves_incomplete")}</Badge>}
                  </div>
                  <div className="mt-1 flex items-center gap-3 text-xs text-[var(--color-muted)]">
                    <span className="flex items-center gap-1">
                      <HardDrive size={12} aria-hidden />
                      {s.files} {tr("snap_files_unit")}
                    </span>
                    <span>{formatBytes(s.bytes)}</span>
                  </div>
                </div>
                <div className="flex items-center gap-1">
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    title={tr("snap_restore")}
                    aria-label={`${tr("snap_restore")}: ${s.tag}`}
                    leftIcon={<RotateCcw size={14} aria-hidden />}
                    onClick={() => void restore(s)}
                  />
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    title={tr("delete")}
                    aria-label={`${tr("delete")}: ${s.tag}`}
                    className="text-[var(--color-bad)] hover:text-[var(--color-bad)]"
                    leftIcon={<Trash2 size={14} aria-hidden />}
                    onClick={() => void remove(s)}
                  />
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>

      {busy && (
        <div role="status" className="flex items-center justify-center gap-2 py-4 text-sm text-[var(--color-muted)]">
          <Spinner size={16} />
          {tr("snap_working")}
        </div>
      )}

      <div className="flex items-start gap-2 rounded-[var(--radius-card)] border border-[var(--color-warn)]/20 bg-[var(--color-warn)]/5 px-4 py-3 text-xs text-[var(--color-warn)]">
        <AlertTriangle size={14} className="mt-0.5 shrink-0" aria-hidden />
        <div className="space-y-1">
          <p>{tr("snap_warning")}</p>
          <ul className="list-disc space-y-0.5 ps-4">
            <li>{tr("snap_limit_keep", { n: SNAPSHOTS_KEPT_PER_NAME })}</li>
            <li>{tr("snap_limit_depth", { n: SNAPSHOT_MAX_DEPTH })}</li>
          </ul>
        </div>
      </div>
    </div>
  );
}
