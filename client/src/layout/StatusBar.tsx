/**
 * The quiet line under the desktop window: the app's engine, how the PS4 on show is reached when
 * that is not the home network, then what is running now (it opens Activity). The PS4s themselves are
 * in the sidebar (layout/ConsoleSwitcher), once.
 */
import { Link } from "react-router";
import { ChevronUp, Loader2, Zap } from "lucide-react";
import { useTr } from "../state/lang";
import { useSettings } from "../state/settings";
import { settingsOf, useConsoleSettingsStore } from "../state/consoleSettings";
import { useConsolesStore } from "../state/consoles";
import { useConsoleStatusStore } from "../state/consoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import { useRunning } from "../components/RunningJobs";
import { consoleOnTailnet, useTailnet, viaText } from "../state/tailnet";

function Dot({ color }: { color: string }) {
  return <span aria-hidden className="inline-block h-2 w-2 shrink-0 rounded-full" style={{ background: color }} />;
}

/** Shown while a connected PS4 is kept awake all the time, so it is no mystery weeks later. */
function KeepAwakeNote() {
  const tr = useTr();
  const byAddr = useConsoleStatusStore((s) => s.byAddr);
  const own = useConsoleSettingsStore((s) => s.byConsole);
  const app = useSettings();
  if (!Object.entries(byAddr).some(([a, rt]) => rt.light === "up" && settingsOf(own, a, app).keepPs4Awake === "always")) return null;
  return (
    <span className="flex items-center gap-1 text-[var(--color-warn)]" title={tr("status_keep_awake_tooltip")}>
      <Zap size={11} aria-hidden />
      {tr("status_keep_awake")}
    </span>
  );
}

export function StatusBar() {
  const tr = useTr();
  const engine = useEngineVersion(10000);
  const selected = useConsolesStore((s) => s.selected);
  const running = useRunning();
  const via = viaText(tr, consoleOnTailnet(useTailnet(), selected));

  const engineColor =
    engine.state === "up" ? "var(--color-good)" : engine.state === "down" ? "var(--color-bad)" : "var(--color-muted)";
  const engineWords =
    engine.state === "up"
      ? tr("engine_running_version", { version: engine.version })
      : engine.state === "down"
        ? tr("engine_down")
        : tr("checking");
  return (
    <div
      data-testid="status-bar"
      className="hidden min-h-9 flex-wrap items-center gap-x-3 gap-y-1 whitespace-nowrap px-8 pb-[calc(var(--safe-bottom)_+_0.35rem)] pt-1.5 text-[0.6875rem] text-[var(--color-muted)] md:flex"
    >
      <div className="flex items-center gap-2" title={engineWords}>
        <Dot color={engineColor} />
        <span>{tr("status_engine")}</span>
        <span className="sr-only">{engineWords}</span>
      </div>
      {via && (
        <Link to="/settings#tailscale" className="rounded-full border border-[var(--color-accent)] px-2 text-[0.625rem]" data-testid="tailnet-chip">
          {via}
        </Link>
      )}
      <KeepAwakeNote />
      <Link
        to={running.length > 0 && running.every((e) => e.kind === "link_list") ? "/send#links" : "/tasks"}
        className="ms-auto flex items-center gap-1.5 rounded-full px-2 py-0.5 hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]"
        data-testid="status-running"
      >
        {running.length > 0 && <Loader2 size={12} className="animate-spin text-[var(--color-accent-bright)]" aria-hidden />}
        <span>
          {running.length === 0
            ? tr("status_nothing_running")
            : running.length === 1
              ? running[0].label || tr(`activity_kind_${running[0].kind}`)
              : tr("activity_running_count", { count: running.length })}
        </span>
        <ChevronUp size={12} aria-hidden />
      </Link>
    </div>
  );
}
