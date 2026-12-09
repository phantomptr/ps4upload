/**
 * Activity › Stats: totals over the activity the app keeps, a 30-day chart, the fastest uploads
 * and the list as CSV. Like the sibling app's Stats tab. Nothing is asked of the PS4.
 */
import { useMemo, useState } from "react";
import { BarChart3, FileDown } from "lucide-react";
import { activityCsv, activityReport } from "../lib/activityReport";
import { logAction } from "../lib/appLog";
import { saveTextFile } from "../lib/desktop";
import { withDetails } from "../lib/errorText";
import { formatBytes, formatDuration } from "../lib/format";
import { useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { EmptyState } from "./EmptyState";

export function ActivityStats() {
  const tr = useTr();
  const entries = useActivity((s) => s.entries);
  const stats = useMemo(() => activityReport(entries), [entries]);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  if (stats.total === 0) return <EmptyState icon={BarChart3} title={tr("stats_empty")} />;

  const exportCsv = async () => {
    try {
      const where = await saveTextFile("ps4upload-activity.csv", tr("stats_export_csv"), activityCsv(entries));
      if (where === null) return;
      logAction(`activity: ${stats.total} entries saved as CSV`);
      setNote({ ok: true, text: where ? tr("file_saved_to", { path: where }) : tr("file_saved_downloads") });
    } catch (e) {
      setNote({ ok: false, text: withDetails(tr, "dialog_failed", e) });
    }
  };
  const peak = Math.max(1, ...stats.daily.map((d) => d.count));
  const tiles: [string, string][] = [
    [tr("stats_total"), String(stats.total)],
    [tr("stats_done"), String(stats.done)],
    [tr("stats_failed"), String(stats.failed)],
    [tr("stats_uploaded"), formatBytes(stats.uploaded)],
    [tr("stats_avg_duration"), formatDuration(Math.round(stats.avgMs / 1000))],
  ];

  return (
    <div className="flex flex-col gap-4" data-testid="activity-stats">
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
        {tiles.map(([label, value]) => (
          <div key={label} className="rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 py-3">
            <div className="text-xs text-[var(--color-muted)]">{label}</div>
            <div className="mt-1 text-lg font-semibold tabular-nums">{value}</div>
          </div>
        ))}
      </div>
      <Card title={tr("stats_daily")}>
        <div className="flex h-28 items-end gap-[3px]" role="img" aria-label={tr("stats_daily")}>
          {stats.daily.map((d) => (
            <div
              key={d.day}
              title={`${d.day}: ${d.count}`}
              className="min-w-0 flex-1 rounded-t-sm bg-[var(--color-accent)]"
              style={{ height: `${Math.max(d.count ? 6 : 2, (d.count / peak) * 100)}%`, opacity: d.count ? 1 : 0.25 }}
            />
          ))}
        </div>
      </Card>
      <div className="grid gap-4 md:grid-cols-2">
        <Card title={tr("stats_breakdown")}>
          <ul className="flex flex-col gap-1.5 text-sm">
            {stats.byKind.map((k) => (
              <li key={k.kind} className="flex justify-between gap-3">
                <span>{tr(`activity_kind_${k.kind}`)}</span>
                <span className="tabular-nums text-[var(--color-muted)]">
                  {tr("stats_kind_counts", { done: k.done, failed: k.failed })}
                </span>
              </li>
            ))}
          </ul>
        </Card>
        <Card title={tr("stats_top_transfers")}>
          {stats.fastest.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("stats_no_uploads")}</p>
          ) : (
            <ul className="flex flex-col gap-1.5 text-sm">
              {stats.fastest.map((f) => (
                <li key={`${f.label}-${f.at}`} className="flex justify-between gap-3">
                  <span className="min-w-0 truncate" dir="auto">
                    {f.label}
                  </span>
                  <span className="shrink-0 tabular-nums text-[var(--color-muted)]">
                    {formatBytes(f.bps)}/s · {formatBytes(f.bytes)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <Button onClick={() => void exportCsv()} leftIcon={<FileDown className="h-4 w-4" aria-hidden />}>
          {tr("stats_export_csv")}
        </Button>
        <span className="text-xs text-[var(--color-muted)]">{tr("stats_window_note")}</span>
      </div>
      {note && (
        <p role="status" className={note.ok ? "text-sm text-[var(--color-good)]" : "text-sm text-[var(--color-bad)]"}>
          {note.text}
        </p>
      )}
    </div>
  );
}
