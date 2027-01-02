import { useMemo, useState } from "react";
import { Link } from "react-router";
import { CheckCircle2, CircleSlash, Eye, Trash2, X, XCircle } from "lucide-react";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { Dialog } from "../components/Dialog";
import { RunningRow, useRunning } from "../components/RunningJobs";
import { useWorkGame } from "../components/useWorkGame";
import { collectionCoverUrl } from "../api/collection";
import {
  KIND_FILTERS,
  OUTCOME_FILTERS,
  matches,
  type ActivityEntry,
  type KindFilter,
  type OutcomeFilter,
} from "../lib/activity";
import { formatBytes, formatDuration } from "../lib/format";
import { useActivity } from "../state/activity";
import { MissedSchedules, StatsCard } from "./ActivityParts";
import { useConsolesStore } from "../state/consoles";
import { useLangStore, useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const selectClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** What the app did: uploads, downloads, installs, sends, uninstalls and saves, with how each
 *  ended. The jobs running now are on top, with Stop where a job can be stopped. */
export default function Activity() {
  const tr = useTr();
  const entries = useActivity((s) => s.entries);
  const clear = useActivity((s) => s.clear);
  const clearRunning = useActivity((s) => s.clearRunning);
  const running = useRunning();
  const [kind, setKind] = useState<KindFilter>("all");
  const [outcome, setOutcome] = useState<OutcomeFilter>("all");
  const [asking, setAsking] = useState(false);

  const shown = useMemo(
    () => entries.filter((e) => e.outcome !== "running" && matches(e, kind, outcome)),
    [entries, kind, outcome],
  );

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_activity")} description={tr("activity_intro")} help="logs" />

      <MissedSchedules />

      <StatsCard entries={entries} />

      {running.length > 0 && (
        <Card
          title={tr("activity_running_title")}
          actions={
            <Button variant="ghost" onClick={clearRunning} data-testid="activity-clear-running">
              <Trash2 className="h-4 w-4" aria-hidden />
              {tr("activity_clear_running")}
            </Button>
          }
        >
          <ul className="flex flex-col gap-4">
            {running.map((e) => (
              <li key={e.id}>
                <RunningRow entry={e} />
              </li>
            ))}
          </ul>
        </Card>
      )}

      <Card
        title={tr("activity_history_title")}
        actions={
          <Button variant="danger" onClick={() => setAsking(true)} disabled={shown.length === 0}>
            <Trash2 className="h-4 w-4" aria-hidden />
            {tr("activity_clear")}
          </Button>
        }
      >
        <div className="mb-4 flex flex-wrap gap-3">
          <label className="flex flex-col gap-1 text-xs text-[var(--color-muted)]">
            {tr("activity_filter_kind")}
            <select className={selectClass} value={kind} onChange={(e) => setKind(e.target.value as KindFilter)}>
              {KIND_FILTERS.map((k) => (
                <option key={k} value={k}>
                  {tr(`activity_filter_${k}`)}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col gap-1 text-xs text-[var(--color-muted)]">
            {tr("activity_filter_result")}
            <select
              className={selectClass}
              value={outcome}
              onChange={(e) => setOutcome(e.target.value as OutcomeFilter)}
            >
              {OUTCOME_FILTERS.map((o) => (
                <option key={o} value={o}>
                  {tr(o === "all" ? "activity_filter_all" : `activity_outcome_${o}`)}
                </option>
              ))}
            </select>
          </label>
        </div>

        {shown.length === 0 ? (
          <p className="text-sm text-[var(--color-muted)]">
            {entries.some((e) => e.outcome !== "running") ? tr("activity_none_match") : tr("activity_empty")}
          </p>
        ) : (
          <ul className="flex flex-col divide-y divide-[var(--color-border)]">
            {shown.map((e) => (
              <Row key={e.id} entry={e} />
            ))}
          </ul>
        )}
        <p className="mt-4 text-xs text-[var(--color-muted)]">{tr("activity_kept_note")}</p>
        <Link
          to="/tasks?view=now"
          className="mt-2 inline-flex text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          {tr("open_transfers")}
        </Link>
      </Card>

      {asking && (
        <Dialog title={tr("activity_clear_title")} onClose={() => setAsking(false)}>
          <p className="text-sm">{tr("activity_clear_confirm", { count: shown.length })}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button variant="ghost" onClick={() => setAsking(false)}>
              {tr("cancel")}
            </Button>
            <Button
              variant="primary"
              onClick={() => {
                const ids = new Set(shown.map((e) => e.id));
                clear((e) => ids.has(e.id));
                setAsking(false);
              }}
            >
              {tr("activity_clear")}
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  );
}

/** The rows of one entry's details: everything it carries, in words. Empty ones are left out. */
export function activityDetails(
  entry: ActivityEntry,
  p: {
    tr: (key: string, vars?: Record<string, string | number>) => string;
    ps4?: string;
    from?: string;
    when: string;
    ended?: string;
    /** Seconds it took (null while running). */
    took: number | null;
    error?: string;
  },
): [string, string | undefined][] {
  const { tr, took } = p;
  const done = entry.bytes ?? 0;
  const total = entry.totalBytes ?? 0;
  const progress =
    total > 0 && done > 0 && done < total
      ? `${formatBytes(done)} / ${formatBytes(total)} (${Math.floor((done / total) * 100)}%)`
      : total || done
        ? formatBytes(total || done)
        : undefined;
  const moved = done || total;
  const speed = took !== null && took >= 1 && moved > 0 ? `${formatBytes(moved / took)}/s` : undefined;
  return [
    ["activity_detail_kind", tr(`activity_kind_${entry.kind}`)],
    ["activity_filter_result", tr(`activity_outcome_${entry.outcome}`)],
    ["activity_detail_console", p.ps4],
    ["activity_detail_from", p.from],
    ["activity_detail_to", entry.detail],
    ["activity_detail_progress", progress],
    ["activity_detail_speed", speed],
    ["activity_detail_started", p.when],
    ["activity_detail_ended", p.ended],
    ["activity_detail_duration", took !== null ? formatDuration(took) : undefined],
    ["activity_detail_error", entry.outcome !== "done" ? p.error : undefined],
  ];
}

export function Row({ entry }: { entry: ActivityEntry }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const consoles = useConsolesStore((s) => s.consoles);
  const ps4 = entry.addr
    ? consoles.find((c) => c.addr === entry.addr)?.name || entry.addr
    : undefined;
  const when = formatDate(entry.startedAt, "datetime", lang);
  const took = entry.endedAt !== null ? (entry.endedAt - entry.startedAt) / 1000 : null;
  const size = entry.totalBytes || entry.bytes;
  const game = useWorkGame(entry);
  const [noArt, setNoArt] = useState(false);
  const art = game && !noArt ? collectionCoverUrl(game.titleId, entry.addr) : null;
  const Icon = entry.outcome === "done" ? CheckCircle2 : entry.outcome === "failed" ? XCircle : CircleSlash;
  const color =
    entry.outcome === "done"
      ? "text-[var(--color-good)]"
      : entry.outcome === "failed"
        ? "text-[var(--color-bad)]"
        : "text-[var(--color-muted)]";
  const error = entry.errorKey ? tr(entry.errorKey) : entry.error;
  const [open, setOpen] = useState(false);
  const from = entry.fromAddr ? consoles.find((c) => c.addr === entry.fromAddr)?.name || entry.fromAddr : undefined;
  const details = activityDetails(entry, { tr, ps4, from, when, took, error, ended: entry.endedAt !== null ? formatDate(entry.endedAt, "datetime", lang) : undefined });
  const iconButton = "grid h-8 w-8 shrink-0 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-2)] hover:text-[var(--color-text)]";
  return (
    <li className="flex gap-3 py-3">
      {art ? (
        // The game's own picture, and how it went on its corner.
        <span className="relative mt-0.5 h-10 w-10 shrink-0" data-testid="activity-art">
          <img src={art} alt="" loading="lazy" className="h-10 w-10 rounded-lg object-cover" onError={() => setNoArt(true)} />
          <Icon className={`absolute -end-1.5 -bottom-1.5 h-5 w-5 rounded-full bg-[var(--color-surface-raised)] ${color}`} aria-hidden />
        </span>
      ) : (
        <Icon className={`mt-0.5 h-5 w-5 shrink-0 ${color}`} aria-hidden />
      )}
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium" dir="auto" title={entry.label}>
          {entry.label || tr(`activity_kind_${entry.kind}`)}
        </p>
        <p className="flex flex-wrap gap-x-3 text-xs text-[var(--color-muted)]">
          <span>{tr(`activity_kind_${entry.kind}`)}</span>
          <span className={color}>{tr(`activity_outcome_${entry.outcome}`)}</span>
          {ps4 && <span dir="auto">{ps4}</span>}
          {size ? <span dir="ltr">{formatBytes(size)}</span> : null}
          <span>{when}</span>
          {took !== null && took >= 1 && <span>{tr("activity_took", { time: formatDuration(took) })}</span>}
        </p>
        {entry.detail && (
          <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={entry.detail}>
            {entry.detail}
          </p>
        )}
        {error && entry.outcome !== "done" && <p className="error-text mt-1 text-xs text-[var(--color-bad)]">{error}</p>}
      </div>
      <button type="button" className={iconButton} onClick={() => setOpen(true)} aria-label={tr("activity_view_tooltip")} title={tr("activity_view_tooltip")}>
        <Eye className="h-4 w-4" aria-hidden />
      </button>
      {entry.outcome !== "running" && (
        <button
          type="button"
          className={iconButton}
          onClick={() => useActivity.getState().clear((e) => e.id === entry.id)}
          aria-label={tr("activity_delete_tooltip")}
          title={tr("activity_delete_tooltip")}
        >
          <X className="h-4 w-4" aria-hidden />
        </button>
      )}
      {open && (
        <Dialog title={entry.label || tr(`activity_kind_${entry.kind}`)} onClose={() => setOpen(false)}>
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm" data-testid="activity-details">
            {details
              .filter(([, v]) => v)
              .map(([k, v]) => (
                <div key={k} className="contents">
                  <dt className="text-[var(--color-muted)]">{tr(k)}</dt>
                  <dd className="min-w-0 [overflow-wrap:anywhere]">{v}</dd>
                </div>
              ))}
          </dl>
        </Dialog>
      )}
    </li>
  );
}
