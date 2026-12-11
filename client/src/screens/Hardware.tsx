import { useEffect, useState } from "react";
import { Link } from "react-router";
import { ScrollText, Thermometer } from "lucide-react";
import { getTemps, needsNewerHelper } from "../api/engine";
import { EmptyState, Spinner } from "../components";
import { Card, PageHeader } from "../components/Card";
import { NetworkInterfacesCard, PeripheralCard, SystemTimeCard, TelemetryCard } from "../components/ConsoleHwCards";
import { HwInfoCard } from "../components/HwInfoCard";
import { FanThreshold } from "../components/FanThreshold";
import { RegistryCompare } from "../components/RegistryCompare";
import { StorageCard } from "../components/StorageCard";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { HISTORY_SAMPLES, linePoints, pushSample, tempRange, type TempSample } from "../lib/hardware";
import { helperState, useConsoleStatus } from "../lib/useConsoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

/** How often the temperatures are read while the screen is open. */
const TEMPS_EVERY_MS = 5000;
const GRAPH_W = 300;
const GRAPH_H = 80;

/** The PS4's temperatures now and over the last minutes, its drives, its fan and its settings.
 *  The health check list is Connection › Health. */
export default function Hardware() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_hardware")} description={tr("hw_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <HardwareView key={ps4.addr} ps4={ps4} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function HardwareView({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const engine = useEngineVersion(15000);
  const engineVersion = engine.state === "up" ? engine.version : undefined;
  const { status, volumes, refresh } = useConsoleStatus(ps4.addr);
  const helper = helperState(status, engineVersion);
  const reads = helper.up && !helper.needsPairing;
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Temperatures addr={ps4.addr} enabled={reads} />
      <HwInfoCard addr={ps4.addr} enabled={reads} />

      <StorageCard addr={ps4.addr} reads={reads} volumes={volumes} refresh={refresh} />

      <p className="text-sm text-[var(--color-muted)] lg:col-span-2">
        {tr("hw_health_moved")}{" "}
        <Link to="/connection?tab=health" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
          {tr("connect_tab_health")}
        </Link>
      </p>

      {reads && <FanThreshold addr={ps4.addr} />}
      {reads && <SystemTimeCard addr={ps4.addr} />}
      {reads && <NetworkInterfacesCard addr={ps4.addr} />}
      {reads && <TelemetryCard addr={ps4.addr} />}
      {reads && <PeripheralCard addr={ps4.addr} />}
      {reads && <RegistryCompare addr={ps4.addr} />}

      {/* The kernel log has its own tab under Logs. */}
      <p className="text-sm lg:col-span-2">
        <Link to="/tasks?tab=logs&log=kernel" className="inline-flex items-center gap-1 font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
          <ScrollText size={13} aria-hidden />
          {tr("hw_kernel_log_link")}
        </Link>
      </p>
    </div>
  );
}

/** The temperatures, read every 5 s while the screen is open and visible; the history stays here
 *  only (it starts again each time the screen opens). */
function Temperatures({ addr, enabled }: { addr: string; enabled: boolean }) {
  const tr = useTr();
  const [history, setHistory] = useState<TempSample[]>([]);
  const [unsupported, setUnsupported] = useState(false);
  // The helper answered, but with no temperature at all (this PS4 doesn't report them).
  const [noTemps, setNoTemps] = useState(false);
  // How busy the processor is, with a helper that says.
  const [usage, setUsage] = useState<number | null>(null);

  useEffect(() => {
    setHistory([]);
    setUnsupported(false);
    setNoTemps(false);
    setUsage(null);
    if (!enabled) return;
    let stopped = false;
    let busy = false;
    const read = async () => {
      if (stopped || busy || document.visibilityState === "hidden") return;
      busy = true;
      try {
        const t = await getTemps(addr, { quiet: true });
        if (stopped) return;
        const any = t.cpu !== null || t.soc !== null;
        setNoTemps(!any);
        setUsage(t.cpuUsage ?? null);
        if (any) setHistory((h) => pushSample(h, Date.now(), t));
      } catch (e) {
        if (!stopped && needsNewerHelper(e)) {
          setUnsupported(true);
          stopped = true;
          clearInterval(timer);
        }
      } finally {
        busy = false;
      }
    };
    const timer = setInterval(() => void read(), TEMPS_EVERY_MS);
    void read();
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [addr, enabled]);

  const last = history[history.length - 1];
  const range = tempRange(history);
  return (
    <Card title={tr("hw_temps_title")} icon={Thermometer}>
      <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("hw_temps_about")}</p>
      {!enabled ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("home_needs_helper")}</p>
      ) : unsupported || (noTemps && !last) ? (
        <EmptyState
          icon={Thermometer}
          title={tr("hw_temps_none_title")}
          body={unsupported ? tr("hw_temps_unsupported") : tr("hw_temps_none_body")}
        />
      ) : !last ? (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]" aria-busy="true">
          <Spinner size={16} />
          {tr("checking")}
        </p>
      ) : (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap gap-6">
            <Reading label={tr("hw_cpu")} value={last.cpu} swatch="var(--color-accent-bright)" />
            <Reading label={tr("hw_soc")} value={last.soc} swatch="var(--color-warn)" />
          </div>
          {usage !== null && (
            <p className="flex items-center gap-2 text-sm" data-testid="hw-cpu-usage">
              <span className="text-[var(--color-muted)]">{tr("hw_cpu_usage")}</span>
              <span className="font-semibold tabular-nums" dir="ltr">
                {usage}%
              </span>
            </p>
          )}
          {range && history.length > 1 && (
            <figure className="flex flex-col gap-1">
              <div className="flex gap-2">
                <div className="flex flex-col justify-between text-[10px] text-[var(--color-muted)]" dir="ltr">
                  <span>{range.max} °C</span>
                  <span>{range.min} °C</span>
                </div>
                <svg
                  viewBox={`0 0 ${GRAPH_W} ${GRAPH_H}`}
                  preserveAspectRatio="none"
                  className="h-24 w-full rounded-[var(--radius-field)] bg-[var(--color-surface)]"
                  role="img"
                  aria-label={tr("hw_graph_label", { minutes: Math.round((HISTORY_SAMPLES * TEMPS_EVERY_MS) / 60000) })}
                >
                  <polyline
                    points={linePoints(history.map((s) => s.cpu), GRAPH_W, GRAPH_H, range)}
                    fill="none"
                    stroke="var(--color-accent-bright)"
                    strokeWidth="2"
                    vectorEffect="non-scaling-stroke"
                  />
                  <polyline
                    points={linePoints(history.map((s) => s.soc), GRAPH_W, GRAPH_H, range)}
                    fill="none"
                    stroke="var(--color-warn)"
                    strokeWidth="2"
                    vectorEffect="non-scaling-stroke"
                  />
                </svg>
              </div>
              <figcaption className="text-xs text-[var(--color-muted)]">
                {tr("hw_graph_caption", { minutes: Math.round((HISTORY_SAMPLES * TEMPS_EVERY_MS) / 60000) })}
              </figcaption>
            </figure>
          )}
        </div>
      )}
    </Card>
  );
}

function Reading({ label, value, swatch }: { label: string; value: number | null; swatch: string }) {
  return (
    <div className="flex items-center gap-2">
      <span className="h-2.5 w-2.5 rounded-full" style={{ background: swatch }} aria-hidden />
      <span className="text-sm text-[var(--color-muted)]">{label}</span>
      <span className="text-2xl font-semibold tabular-nums" dir="ltr">
        {value === null ? "—" : `${value} °C`}
      </span>
    </div>
  );
}
