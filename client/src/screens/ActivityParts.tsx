/** Activity's figures for the last 30 days, and the automations that were missed. */
import { useCallback, useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { CalendarX2, Play } from "lucide-react";
import { listSchedules, runSchedule, updateSchedule, type ScheduledTask } from "../api/engine";
import { ActionFailed, Button, Card, ErrorCard, type FailedAction } from "../components";
import type { ActivityEntry } from "../lib/activity";
import { taskName } from "../lib/schedules";
import { activityStats, STATS_DAYS } from "../lib/activityStats";
import { logAction } from "../lib/appLog";
import { formatBytes } from "../lib/format";
import { useLangStore, useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

export function StatsCard({ entries }: { entries: readonly ActivityEntry[] }) {
  const tr = useTr();
  // The figures count from when the screen opened (they need no ticking clock).
  const [now] = useState(() => Date.now());
  const s = useMemo(() => activityStats(entries, now), [entries, now]);
  const figures: { key: string; value: string; tone?: string }[] = [
    { key: "activity_stat_done", value: String(s.done), tone: "text-[var(--color-good)]" },
    { key: "activity_stat_failed", value: String(s.failed), tone: s.failed ? "text-[var(--color-bad)]" : undefined },
    { key: "activity_stat_stopped", value: String(s.stopped) },
    { key: "activity_stat_bytes", value: formatBytes(s.bytes) },
  ];
  return (
    <Card title={tr("activity_stats_title", { days: STATS_DAYS })}>
      <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4" data-testid="activity-stats">
        {figures.map((f) => (
          <div key={f.key} className="rounded-[var(--radius-field)] bg-[var(--color-surface)] px-3 py-2">
            <dt className="text-xs text-[var(--color-muted)]">{tr(f.key)}</dt>
            <dd className={`text-lg font-semibold tabular-nums ${f.tone ?? ""}`} dir="ltr">
              {f.value}
            </dd>
          </div>
        ))}
      </dl>
      {s.topKind && (
        <p className="mt-3 text-xs text-[var(--color-muted)]">
          {tr("activity_stat_top", { kind: tr(`activity_kind_${s.topKind}`) })}
        </p>
      )}
    </Card>
  );
}

/** Automations whose time came while the engine was not running: run them now, or let it go. */
export function MissedSchedules() {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [tasks, setTasks] = useState<ScheduledTask[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [failed, setFailed] = useState<FailedAction | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const load = useCallback(async () => {
    setError(null);
    try {
      setTasks(await listSchedules({ quiet: true }));
    } catch (e) {
      setError(e);
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);
  const dateText = (ms: number) => {
    return formatDate(ms, "datetime", lang);
  };
  const act = async (id: string, what: string, action: string, job: () => Promise<void>) => {
    setBusy(id);
    setFailed(null);
    try {
      await job();
      logAction(`schedule: ${what}`);
      await load();
    } catch (e) {
      setFailed({ action, error: e });
    } finally {
      setBusy(null);
    }
  };
  const missed = (tasks ?? []).filter((t) => t.missedMs);
  if (!error && missed.length === 0) return null;
  return (
    <Card title={tr("activity_missed_title")}>
      {failed && <ActionFailed failed={failed} onDismiss={() => setFailed(null)} />}
      {error ? (
        <ErrorCard error={error} onRetry={() => void load()} />
      ) : (
        <ul className="flex flex-col divide-y divide-[var(--color-border)]" data-testid="missed-schedules">
          {missed.map((t) => (
            <li key={t.id} className="flex flex-wrap items-center gap-3 py-3">
              <CalendarX2 className="h-5 w-5 shrink-0 text-[var(--color-warn)]" aria-hidden />
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium" dir="auto">
                  {taskName(t, tr)}
                </p>
                <p className="text-xs text-[var(--color-muted)]">{tr("schedule_missed", { time: dateText(t.missedMs ?? 0) })}</p>
              </div>
              <Button
                size="sm"
                variant="secondary"
                loading={busy === t.id}
                disabled={busy !== null || t.running}
                leftIcon={<Play className="h-3.5 w-3.5" aria-hidden />}
                onClick={() =>
                  void act(t.id, "run missed", tr("schedule_run_now"), async () => {
                    await runSchedule(t.id);
                    await updateSchedule(t.id, { clearMissed: true });
                  })
                }
              >
                {tr("schedule_run_now")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy !== null}
                onClick={() => void act(t.id, "dismiss missed", tr("dismiss"), () => updateSchedule(t.id, { clearMissed: true }))}
              >
                {tr("dismiss")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <Link
        to="/settings#schedules"
        className="mt-2 inline-flex text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
      >
        {tr("activity_missed_open")}
      </Link>
    </Card>
  );
}
