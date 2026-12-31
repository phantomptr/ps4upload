import { Link } from "react-router";
import { useShallow } from "zustand/react/shallow";
import { Activity as ActivityIcon, Loader2, Square } from "lucide-react";
import type { ActivityEntry } from "../lib/activity";
import { formatBytes, percent } from "../lib/format";
import { stopActivity, useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { ProgressBar } from "./ProgressBar";

/** The jobs running now (newest first). */
export function useRunning(): ActivityEntry[] {
  return useActivity(useShallow((s) => s.entries.filter((e) => e.outcome === "running")));
}

/** One running job: what it is, how far, and Stop when it can be stopped. Installs on the PS4
 *  cannot be stopped from here; they link to Install. */
export function RunningRow({ entry, compact = false }: { entry: ActivityEntry; compact?: boolean }) {
  const tr = useTr();
  const canStop = useActivity((s) => !!s.stoppable[entry.id]);
  const total = entry.totalBytes ?? 0;
  const done = entry.bytes ?? 0;
  const what = tr(`activity_kind_${entry.kind}`);
  const isInstall = entry.kind === "install" || entry.kind === "install_file";
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-2">
        <div className="min-w-0 flex-1">
          <p className={compact ? "truncate text-xs font-medium" : "truncate text-sm font-medium"} dir="auto" title={entry.label}>
            {entry.label || what}
          </p>
          <p className="truncate text-xs text-[var(--color-muted)]">
            {what}
            {total > 0 && (
              <span dir="ltr">
                {" · "}
                {compact ? `${percent(done, total)}%` : `${formatBytes(done)} / ${formatBytes(total)} (${percent(done, total)}%)`}
              </span>
            )}
          </p>
        </div>
        {entry.kind === "link_list" && !compact && (
          <Link to="/send#links" className="text-xs font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
            {tr("linklist_open")}
          </Link>
        )}
        {canStop ? (
          <Button
            variant="ghost"
            className={compact ? "min-h-7 px-2 text-xs" : undefined}
            onClick={() => stopActivity(entry.id)}
            aria-label={tr("activity_stop_name", { name: entry.label || what })}
          >
            <Square className="h-3.5 w-3.5" aria-hidden />
            {tr("activity_stop")}
          </Button>
        ) : isInstall && !compact ? (
          <Link to="/send" className="text-xs font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
            {tr("open_install")}
          </Link>
        ) : null}
      </div>
      <ProgressBar label={entry.label || what} value={total > 0 ? percent(done, total) : null} />
    </div>
  );
}

/** Tasks › Now: the lists of download links that run, beside the uploads. */
export function RunningLinkLists({ entries }: { entries: readonly ActivityEntry[] }) {
  if (entries.length === 0) return null;
  return (
    <ul className="flex flex-col gap-3" data-testid="running-link-lists">
      {entries.map((e) => (
        <li key={e.id} className="surface-panel p-4">
          <RunningRow entry={e} />
        </li>
      ))}
    </ul>
  );
}

/** Desktop: under the sidebar's screens while something runs. */
export function SidebarRunning() {
  const tr = useTr();
  const running = useRunning();
  if (running.length === 0) return null;
  return (
    <section aria-label={tr("activity_running_title")} className="mx-3 mt-3 flex flex-col gap-2 rounded-[var(--radius-field)] border border-[var(--color-border)] p-3">
      <Link to="/tasks" className="flex items-center gap-2 text-xs font-semibold text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
        <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
        {tr("activity_running_count", { count: running.length })}
      </Link>
      {running.slice(0, 3).map((e) => (
        <RunningRow key={e.id} entry={e} compact />
      ))}
    </section>
  );
}

/** Phone: a pill above the bottom bar while something runs; it opens Activity. */
export function PhoneRunningPill() {
  const tr = useTr();
  const running = useRunning();
  if (running.length === 0) return null;
  const first = running[0];
  const total = first.totalBytes ?? 0;
  return (
    <Link
      to="/tasks"
      className="glass-bar fixed inset-x-6 bottom-[calc(var(--safe-bottom)_+_var(--nav-bar-gap)_+_var(--nav-bar-h)_+_0.5rem)] z-20 flex items-center gap-2 rounded-full border border-[var(--glass-edge)] px-4 py-2 text-sm shadow-[var(--shadow-2)] md:hidden"
    >
      <ActivityIcon className="h-4 w-4 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
      <span className="min-w-0 flex-1 truncate">
        {running.length > 1
          ? tr("activity_running_count", { count: running.length })
          : first.label || tr(`activity_kind_${first.kind}`)}
      </span>
      {running.length === 1 && total > 0 && (
        <span dir="ltr" className="text-xs text-[var(--color-muted)]">
          {percent(first.bytes ?? 0, total)}%
        </span>
      )}
    </Link>
  );
}
