/**
 * The quiet line under the desktop window: the app's engine, the PS4 on show (with its firmware)
 * and a dot per other saved PS4, then what is running now (it opens Activity).
 */
import { Link } from "react-router";
import { ChevronUp, Loader2, Zap } from "lucide-react";
import { useTr } from "../state/lang";
import { useSettings } from "../state/settings";
import { settingsOf, useConsoleSettingsStore } from "../state/consoleSettings";
import { useConsolesStore } from "../state/consoles";
import { lightColor, lightKey, useConsoleRuntime, useConsoleStatusStore, UNKNOWN } from "../state/consoleStatus";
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
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const byAddr = useConsoleStatusStore((s) => s.byAddr);
  const active = consoles.find((c) => c.addr === selected);
  const rt = useConsoleRuntime(active?.addr);
  const running = useRunning();
  const via = viaText(tr, consoleOnTailnet(useTailnet(), active?.addr));
  const others = consoles.filter((c) => c.addr !== selected);

  const engineColor =
    engine.state === "up" ? "var(--color-good)" : engine.state === "down" ? "var(--color-bad)" : "var(--color-muted)";
  const engineWords =
    engine.state === "up"
      ? tr("engine_running_version", { version: engine.version })
      : engine.state === "down"
        ? tr("engine_down")
        : tr("checking");
  const name = active ? active.name || tr("ps4_default_name") : null;
  const tooltip = active
    ? [
        `${name} — ${active.addr}`,
        tr(lightKey(rt.light)),
        rt.status?.helperVersion ? tr("status_helper_version", { version: rt.status.helperVersion }) : null,
      ]
        .filter(Boolean)
        .join("\n")
    : tr("no_consoles");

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
      <span className="h-3 w-px bg-[var(--color-border)]" aria-hidden />
      <div className="flex items-center gap-2" title={tooltip}>
        <Dot color={lightColor(active ? rt.light : "unknown")} />
        {/* The dot says whether it answers; the words stay at full strength, small as they are. */}
        <span dir="auto">
          {name ?? tr("no_consoles")}
        </span>
        {active && <span className="sr-only">{tr(lightKey(rt.light))}</span>}
        {active && rt.light === "up" && rt.status?.firmware && (
          <span className="rounded-full border border-[var(--color-border-strong)] px-2 font-mono text-[0.625rem]" dir="ltr">
            {tr("status_fw", { version: rt.status.firmware })}
          </span>
        )}
        {via && (
          <Link to="/settings#tailscale" className="rounded-full border border-[var(--color-accent)] px-2 text-[0.625rem]" data-testid="tailnet-chip">
            {via}
          </Link>
        )}
      </div>
      {others.length > 0 && (
        <div className="flex items-center gap-1.5">
          {others.map((c) => {
            const light = (byAddr[c.addr] ?? UNKNOWN).light;
            const label = `${c.name || tr("ps4_default_name")} — ${tr(lightKey(light))}`;
            return (
              <span key={c.addr} title={label} className="inline-flex items-center rounded-full px-1 py-0.5 ring-1 ring-inset ring-[var(--color-border)]">
                <Dot color={lightColor(light)} />
                <span className="sr-only">{label}</span>
              </span>
            );
          })}
        </div>
      )}
      <KeepAwakeNote />
      <Link
        to="/tasks"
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
