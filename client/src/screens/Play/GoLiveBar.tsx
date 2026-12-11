import { useEffect } from "react";
import { Radio } from "lucide-react";

import { formatElapsed, formatKbps, isLive } from "../../lib/goLive";
import { useGoLiveStore } from "../../state/goLive";
import { useTr } from "../../state/lang";

/** How often a run is looked at while the stream is on show. */
const POLL_MS = 3000;

/** Keeps Go live's state fresh while the stream is on show. */
export function useGoLivePolling(on: boolean): void {
  const refresh = useGoLiveStore((s) => s.refresh);
  useEffect(() => {
    if (!on) return;
    void refresh();
    const t = window.setInterval(() => void refresh(), POLL_MS);
    return () => window.clearInterval(t);
  }, [on, refresh]);
}

/** Stream, on the bar: with the dot that says it goes live, beating while it is. */
export function GoLiveBarIcon() {
  const live = useGoLiveStore((s) => isLive(s.status?.live));
  return (
    <span className="relative inline-flex">
      <Radio size={16} />
      <span
        aria-hidden
        className={`absolute -end-1 -top-1 h-2 w-2 rounded-full bg-[var(--color-danger,#dc2626)] ${live ? "animate-pulse" : "opacity-80"}`}
      />
    </span>
  );
}

/** On the picture while a broadcast runs. */
export function GoLiveChip() {
  const tr = useTr();
  const run = useGoLiveStore((s) => s.status?.live ?? null);
  if (!isLive(run) || !run) return null;
  const words =
    run.phase === "live"
      ? tr("golive_state_live")
      : run.phase === "waiting_for_play"
        ? tr("golive_waiting_short")
        : run.phase === "reconnecting"
          ? tr("golive_state_retrying")
          : run.phase === "stopping"
            ? tr("golive_state_stopping")
            : tr("golive_state_connecting");
  return (
    <div className="pointer-events-none absolute end-3 top-14 z-20 flex items-center gap-2" data-testid="golive-chip">
      <span className="rounded-full bg-[var(--color-danger,#dc2626)] px-2 py-0.5 text-xs font-semibold text-white">
        {words}
        {run.live_s !== null && ` ${formatElapsed(run.live_s)}`}
      </span>
      {run.phase === "live" && <span className="rounded-full bg-black/60 px-2 py-0.5 text-xs text-white">{formatKbps(run.kbps)}</span>}
    </div>
  );
}
