import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { ArrowUp, ChevronRight, File as FileIcon, Folder, HardDrive, Loader2, Play, Square } from "lucide-react";
import {
  cancelDiskUsage,
  diskUsageStatus,
  getVolumes,
  startDiskUsage,
  type DiskUsage as DiskUsageScan,
  type DuDir,
  type Volume,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { EmptyState, ErrorCard } from "../components";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { ProgressBar } from "../components/ProgressBar";
import { logAction } from "../lib/appLog";
import { driveChoices, folderAt, noteKey, partialKey, share, trailPath } from "../lib/diskUsage";
import { needsConnection } from "../lib/errorText";
import { formatBytes, formatDuration } from "../lib/format";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { formatNumber } from "../lib/formatDate";

const POLL_MS = 800;
const selectClass =
  "min-h-9 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm";

export default function DiskUsage() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_disk_usage")} description={tr("du_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <Sizer key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function Sizer({ addr }: { addr: string }) {
  const tr = useTr();
  const [volumes, setVolumes] = useState<Volume[]>([]);
  const [path, setPath] = useState("/user");
  const [scan, setScan] = useState<DiskUsageScan | null>(null);
  const [error, setError] = useState<{ error: unknown; connection: boolean } | null>(null);
  const [trail, setTrail] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    getVolumes(addr, { quiet: true })
      .then((v) => live && setVolumes(v))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [addr]);

  const choices = useMemo(() => driveChoices(volumes), [volumes]);
  const running = scan?.state === "running";

  // Follow a running walk until it ends.
  useEffect(() => {
    if (!scan || scan.state !== "running") return;
    let live = true;
    const timer = setTimeout(() => {
      diskUsageStatus(scan.id, { quiet: true })
        .then((s) => live && setScan(s))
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

  const start = async () => {
    setBusy(true);
    setError(null);
    setTrail([]);
    logAction(`disk usage: ${path}`);
    try {
      setScan(await startDiskUsage(addr, path));
    } catch (e) {
      setError({ error: e, connection: needsConnection(e) });
    } finally {
      setBusy(false);
    }
  };

  const stop = async () => {
    if (!scan) return;
    try {
      setScan(await cancelDiskUsage(scan.id));
    } catch (e) {
      setError({ error: e, connection: needsConnection(e) });
    }
  };

  const tree = scan?.tree;
  const here = tree ? folderAt(tree, trail) : null;
  const partial = partialKey(scan?.partial);

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <div className="flex flex-wrap items-end gap-2">
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("du_drive")}</span>
            <select className={selectClass} value={path} onChange={(e) => setPath(e.target.value)} disabled={running}>
              {choices.map((c) => (
                <option key={c.path} value={c.path}>
                  {`${tr(c.key, c.params)} (${c.path})`}
                </option>
              ))}
            </select>
          </label>
          {running ? (
            <Button onClick={() => void stop()}>
              <Square className="h-4 w-4" aria-hidden />
              {tr("du_stop")}
            </Button>
          ) : (
            <Button variant="primary" onClick={() => void start()} disabled={busy}>
              {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
              {tr("du_start")}
            </Button>
          )}
        </div>
        <p className="mt-3 text-xs text-[var(--color-muted)]">{tr("du_hint")}</p>
        {error && (
          <div className="mt-3">
            <ErrorCard
              error={error.error}
              onRetry={running ? undefined : () => void start()}
              retrying={busy}
              action={
                error.connection ? (
                  <Link to="/connection" className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                    {tr("open_connection")}
                  </Link>
                ) : undefined
              }
            />
          </div>
        )}
      </Card>

      {!scan && !error && <EmptyState icon={HardDrive} title={tr("du_empty", { button: tr("du_start") })} />}

      {scan && (
        <Card>
          <div className="flex flex-col gap-2 text-sm">
            <p className="font-medium" dir="auto">
              {running
                ? tr("du_reading", { path: scan.path })
                : scan.state === "failed"
                  ? tr("du_failed", { path: scan.path })
                  : tr("du_done", { path: scan.path })}
            </p>
            <p className="text-[var(--color-muted)]">
              {tr("du_counts", {
                dirs: formatNumber(scan.dirsScanned),
                files: formatNumber(scan.files),
                size: formatBytes(scan.bytes),
                time: formatDuration(scan.elapsedMs / 1000),
              })}
            </p>
            {running && <ProgressBar value={null} label={tr("du_reading", { path: scan.path })} />}
            {scan.state === "failed" && scan.error && (
              <ErrorCard
                title={tr("err_request_failed")}
                detail={tr("err_details", { details: scan.error })}
                onRetry={() => void start()}
                retrying={busy}
              />
            )}
            {partial && <p className="text-[var(--color-warn)]">{tr(partial)}</p>}
            {scan.skipped > 0 && !running && (
              <p className="text-xs text-[var(--color-muted)]">{tr("du_skipped", { n: formatNumber(scan.skipped) })}</p>
            )}
          </div>
        </Card>
      )}

      {tree && here && scan && (
        <FolderView root={scan.path} trail={trail} folder={here} onTrail={setTrail} />
      )}
    </div>
  );
}

function FolderView({
  root,
  trail,
  folder,
  onTrail,
}: {
  root: string;
  trail: string[];
  folder: DuDir;
  onTrail: (t: string[]) => void;
}) {
  const tr = useTr();
  const crumbs = [root, ...trail];
  return (
    <section className="surface-panel overflow-hidden" aria-label={tr("du_folders")}>
      <div className="flex flex-col gap-2 border-b border-[var(--color-border)] p-3 sm:p-4">
        <nav aria-label={tr("files_location")} className="flex min-w-0 flex-wrap items-center gap-1 text-sm" dir="ltr">
          {crumbs.map((name, i) => (
            <span key={`${i}-${name}`} className="flex items-center gap-1">
              {i > 0 && <ChevronRight className="h-3.5 w-3.5 text-[var(--color-muted)]" aria-hidden />}
              <button
                type="button"
                onClick={() => onTrail(trail.slice(0, i))}
                aria-current={i === crumbs.length - 1 ? "location" : undefined}
                className="rounded px-1.5 py-0.5 font-mono hover:bg-[var(--color-surface-2)]"
              >
                {name}
              </button>
            </span>
          ))}
        </nav>
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <Button onClick={() => onTrail(trail.slice(0, -1))} disabled={!trail.length} title={tr("up_one_level")}>
            <ArrowUp className="h-4 w-4" aria-hidden />
            <span className="max-sm:sr-only">{tr("up_one_level")}</span>
          </Button>
          <span className="text-[var(--color-muted)]" dir="auto">
            {tr("du_folder_total", {
              size: formatBytes(folder.bytes),
              files: formatNumber(folder.files),
              dirs: formatNumber(folder.dirs),
            })}
            {" · "}
            <span className="font-mono" dir="ltr">
              {trailPath(root, trail)}
            </span>
          </span>
        </div>
      </div>
      {folder.children.length === 0 && folder.topFiles.length === 0 && (
        <p className="p-4 text-sm text-[var(--color-muted)]">
          {noteKey(folder.note) ? tr(noteKey(folder.note) ?? "") : tr("folder_empty")}
        </p>
      )}
      <ul className="divide-y divide-[var(--color-border)]">
        {folder.children.map((c) => {
          const why = noteKey(c.note);
          const pct = share(c.bytes, folder.bytes);
          const opens = !c.note && (c.children.length > 0 || c.topFiles.length > 0);
          return (
            <li key={c.name} className="flex flex-col gap-1 px-3 py-2 sm:px-4">
              <div className="flex items-center gap-3">
                <Folder className="h-5 w-5 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
                <div className="min-w-0 flex-1">
                  {opens ? (
                    <button
                      type="button"
                      onClick={() => onTrail([...trail, c.name])}
                      className="block max-w-full truncate text-start text-sm font-medium hover:underline"
                      dir="auto"
                    >
                      {c.name}
                    </button>
                  ) : (
                    <span className="block truncate text-sm font-medium" dir="auto">
                      {c.name}
                    </span>
                  )}
                  {why && <span className="block text-xs text-[var(--color-muted)]">{tr(why)}</span>}
                </div>
                <span className="shrink-0 text-end text-sm tabular-nums">
                  {formatBytes(c.bytes)}
                  <span className="block text-xs text-[var(--color-muted)]">{`${pct.toFixed(pct >= 10 ? 0 : 1)}%`}</span>
                </span>
              </div>
              <ProgressBar value={pct} label={tr("du_share_of", { name: c.name })} tone="muted" />
            </li>
          );
        })}
        {folder.moreDirs > 0 && (
          <li className="px-3 py-2 text-sm text-[var(--color-muted)] sm:px-4">
            {tr("du_more_folders", { n: formatNumber(folder.moreDirs), size: formatBytes(folder.moreDirsBytes) })}
          </li>
        )}
        {folder.topFiles.map((f) => (
          <li key={`f-${f.name}`} className="flex items-center gap-3 px-3 py-2 sm:px-4">
            <FileIcon className="h-5 w-5 shrink-0 text-[var(--color-muted)]" aria-hidden />
            <span className="min-w-0 flex-1 truncate text-sm" dir="auto">
              {f.name}
            </span>
            <span className="shrink-0 text-sm tabular-nums">{formatBytes(f.size)}</span>
          </li>
        ))}
        {folder.moreFiles > 0 && (
          <li className="px-3 py-2 text-sm text-[var(--color-muted)] sm:px-4">
            {tr("du_more_files", { n: formatNumber(folder.moreFiles), size: formatBytes(folder.moreBytes) })}
          </li>
        )}
      </ul>
    </section>
  );
}
