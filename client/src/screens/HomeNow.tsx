import { useState } from "react";
import { Link } from "react-router";
import { ArrowRight, Loader2, Square } from "lucide-react";
import { useShallow } from "zustand/react/shallow";

import { collectionCoverUrl } from "../api/collection";
import { Button } from "../components/Button";
import { RateFigures } from "../components/RateFigures";
import { useRunning } from "../components/RunningJobs";
import { useWorkGame } from "../components/useWorkGame";
import type { ActivityEntry } from "../lib/activity";
import { formatBytes } from "../lib/format";
import { stopActivity, useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";

/** The job in front: the newest that says how far it is, else the newest. */
export function firstOf(running: readonly ActivityEntry[]): ActivityEntry | null {
  return running.find((e) => (e.totalBytes ?? 0) > 0) ?? running[0] ?? null;
}

/** How far, in whole percent; null when a job does not say. Never 100 while it still runs. */
export function pctOf(e: Pick<ActivityEntry, "bytes" | "totalBytes">): number | null {
  const total = e.totalBytes ?? 0;
  return total > 0 ? Math.max(0, Math.min(99, Math.floor(((e.bytes ?? 0) / total) * 100))) : null;
}

/**
 * What runs right now, first on Home while something does: the job in front with its game's picture,
 * how far it is in one large number, and the rest as one line. Nothing at all when nothing runs.
 */
export function NowCard() {
  const running = useRunning();
  const waiting = useInstallQueue(useShallow((s) => s.items.filter((i) => i.state === "waiting").length));
  const first = firstOf(running);
  if (!first) return null;
  return <Now key={first.id} first={first} more={running.length - 1} waiting={waiting} />;
}

function Now({ first, more, waiting }: { first: ActivityEntry; more: number; waiting: number }) {
  const tr = useTr();
  const canStop = useActivity((s) => !!s.stoppable[first.id]);
  const consoles = useConsolesStore((s) => s.consoles);
  const ps4 = first.addr && consoles.length > 1 ? consoles.find((c) => c.addr === first.addr)?.name || first.addr : "";
  const game = useWorkGame(first);
  const [noArt, setNoArt] = useState<string | null>(null);
  const art = game && noArt !== game.titleId ? collectionCoverUrl(game.titleId, first.addr) : null;
  const what = tr(`activity_kind_${first.kind}`);
  const name = game?.name || first.label || what;
  const pct = pctOf(first);
  const done = first.bytes ?? 0;
  const total = first.totalBytes ?? 0;
  const rest = [
    more > 0 && tr("home_now_more", { n: more }, `${more} more running`),
    waiting > 0 && tr("home_now_waiting", { n: waiting }, `${waiting} waiting`),
  ].filter(Boolean);
  return (
    <section className="surface-panel play-stage" aria-label={tr("activity_running_title")} data-testid="home-now">
      {art && (
        <>
          <div className="play-stage-light" aria-hidden>
            <img src={art} alt="" />
          </div>
          <div className="play-stage-art" aria-hidden data-testid="home-now-art">
            <img src={art} alt="" onError={() => setNoArt(game?.titleId ?? null)} />
          </div>
        </>
      )}
      <div className={art ? "play-stage-text" : "p-5 sm:p-6"}>
        <p className="flex flex-wrap items-center gap-x-2 text-sm text-[var(--color-muted)]">
          <Loader2 size={15} className="animate-spin motion-reduce:animate-none" aria-hidden />
          <span className="font-medium">{what}</span>
          {ps4 && <span dir="auto">· {ps4}</span>}
        </p>
        <h2 className="mt-1 truncate text-lg font-semibold tracking-[-0.01em]" dir="auto" title={first.label}>
          {name}
        </h2>
        <div className="mt-2 flex flex-wrap items-baseline gap-x-4 gap-y-1">
          {pct !== null && (
            <span className="font-display text-[2rem] leading-none font-semibold tabular-nums tracking-[-0.03em]" dir="ltr" data-testid="home-now-pct">
              {pct}%
            </span>
          )}
          {total > 0 && (
            <span className="text-sm tabular-nums text-[var(--color-muted)]">
              <span dir="ltr">
                {formatBytes(done)} / {formatBytes(total)}
              </span>
              <RateFigures id={first.id} done={done} total={total} prefix=" · " />
            </span>
          )}
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 empty:hidden">
          {canStop && (
            <Button size="sm" variant="secondary" leftIcon={<Square size={13} aria-hidden />} onClick={() => stopActivity(first.id)} aria-label={tr("activity_stop_name", { name })}>
              {tr("activity_stop")}
            </Button>
          )}
          <Link to="/tasks" className="flex min-h-8 items-center gap-1.5 text-sm font-medium underline-offset-2 hover:underline" data-testid="home-now-all">
            {rest.length > 0 ? rest.join(" · ") : tr("home_see_all")}
            <ArrowRight size={14} aria-hidden className="shrink-0 rtl:rotate-180" />
          </Link>
        </div>
      </div>
      <span className="now-bar" role="progressbar" aria-label={name} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? undefined}>
        <span className={pct === null ? "is-unknown" : ""} style={pct === null ? undefined : { width: `${Math.max(1, pct)}%` }} />
      </span>
    </section>
  );
}
