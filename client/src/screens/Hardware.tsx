import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { CheckCircle2, CircleDashed, RefreshCw, Thermometer, TriangleAlert, XCircle, HardDrive, Stethoscope } from "lucide-react";
import { EngineError, ejectUsb, getConsoleClock, getTemps, needsNewerHelper, statPath } from "../api/engine";
import { Button, EmptyState, Spinner } from "../components";
import { Card, PageHeader } from "../components/Card";
import { Dialog } from "../components/Dialog";
import { DriveSpace } from "../components/DriveSpace";
import { HwInfoCard } from "../components/HwInfoCard";
import { NetworkCard } from "../components/NetworkCard";
import { FanThreshold } from "../components/FanThreshold";
import { RegistryCompare } from "../components/RegistryCompare";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { LOW_SPACE_BYTES, driveRows } from "../lib/drives";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { errorWords, useActivity } from "../state/activity";
import {
  HISTORY_SAMPLES,
  healthChecks,
  linePoints,
  pushSample,
  tempRange,
  type CheckTone,
  type HealthCheck,
  type TempSample,
} from "../lib/hardware";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { helperState, useConsoleStatus } from "../lib/useConsoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

/** How often the temperatures are read while the screen is open. */
const TEMPS_EVERY_MS = 5000;
const GRAPH_W = 300;
const GRAPH_H = 80;

/** The PS4's temperatures now and over the last minutes, its drives, and a health check list. */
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
  const savedPort = usePayloadsStore((s) => s.ports[ps4.addr] ?? null);
  const goldhen = useGoldhen(ps4.addr, reads);
  const clock = useClockOffset(ps4.addr, reads);
  const [eject, setEject] = useState<{ path: string; label: string } | null>(null);
  const [ejectNote, setEjectNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [ejecting, setEjecting] = useState(false);

  const doEject = async (path: string, label: string) => {
    setEjecting(true);
    logAction(`usb: eject ${path}`);
    const { start, finish } = useActivity.getState();
    const act = start("eject", label, { addr: ps4.addr, detail: path });
    try {
      await ejectUsb(ps4.addr, path);
      finish(act, "done");
      setEjectNote({ ok: true, text: tr("usb_ejected", { name: label }) });
      void refresh();
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setEjectNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setEjecting(false);
      setEject(null);
    }
  };

  const rows = volumes ? driveRows(volumes) : [];
  const internal = rows.find((r) => r.kind === "internal");
  const checks = healthChecks({
    helper: status.state === "done" ? helper : status.state === "error" ? { up: false, needsPairing: false } : null,
    engineVersion,
    internalFree: internal && internal.total > 0 ? internal.free : null,
    lowSpaceBytes: LOW_SPACE_BYTES,
    goldhen: goldhen.value,
    savedPort,
    defaultPort: ELF_LOADER_PORT,
    clockOffsetS: clock.value,
  });

  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Temperatures addr={ps4.addr} enabled={reads} />
      <HwInfoCard addr={ps4.addr} enabled={reads} />

      <Card title={tr("storage")} icon={HardDrive}>
        <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("hw_storage_about")}</p>
        {reads && volumes ? (
          <DriveSpace volumes={volumes} onEject={(path, label) => setEject({ path, label })} />
        ) : (
          <p className="text-sm text-[var(--color-muted)]">{tr("home_needs_helper")}</p>
        )}
        {ejectNote && (
          <p
            role={ejectNote.ok ? "status" : "alert"}
            className={`error-text mt-3 text-sm ${ejectNote.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}
          >
            {ejectNote.text}
          </p>
        )}
        {eject && (
          <Dialog title={tr("usb_eject_title", { name: eject.label })} onClose={() => setEject(null)}>
            <p className="text-sm">{tr("usb_eject_confirm")}</p>
            <div className="mt-4 flex justify-end gap-2">
              <Button onClick={() => setEject(null)}>{tr("cancel")}</Button>
              <Button variant="primary" disabled={ejecting} onClick={() => void doEject(eject.path, eject.label)}>
                {tr("usb_eject")}
              </Button>
            </div>
          </Dialog>
        )}
      </Card>

      <Card
        className="lg:col-span-2"
        icon={Stethoscope}
        title={tr("hw_health_title")}
        actions={
          <Button
            variant="ghost"
            onClick={() => {
              void refresh();
              goldhen.recheck();
              clock.recheck();
            }}
          >
            <RefreshCw className="h-4 w-4" aria-hidden />
            {tr("check_again")}
          </Button>
        }
      >
        <p className="text-xs text-[var(--color-muted)]">{tr("hw_health_about")}</p>
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {checks.map((c) => (
            <CheckRow key={c.id} check={c} />
          ))}
        </ul>
      </Card>

      <div id="network-card" className="scroll-mt-4 lg:col-span-2">
        <NetworkCard addr={ps4.addr} ready={reads} />
      </div>

      {reads && <FanThreshold addr={ps4.addr} />}
      {reads && <RegistryCompare addr={ps4.addr} />}
    </div>
  );
}

const TONE_ICON: Record<CheckTone, { Icon: typeof CheckCircle2; color: string }> = {
  good: { Icon: CheckCircle2, color: "text-[var(--color-good)]" },
  warn: { Icon: TriangleAlert, color: "text-[var(--color-warn)]" },
  bad: { Icon: XCircle, color: "text-[var(--color-bad)]" },
  idle: { Icon: CircleDashed, color: "text-[var(--color-muted)]" },
};

function CheckRow({ check }: { check: HealthCheck }) {
  const tr = useTr();
  const { Icon, color } = TONE_ICON[check.tone];
  return (
    <li className="flex gap-3 py-3">
      <Icon className={`mt-0.5 h-5 w-5 shrink-0 ${color}`} aria-hidden />
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">{tr(`hw_check_${check.id}`)}</p>
        <p className="text-sm text-[var(--color-muted)]">{tr(check.key, check.params)}</p>
        {check.fixKey && (
          <p className="mt-1 text-sm">
            {tr(check.fixKey)}
            {check.fixTo && (
              <>
                {" "}
                <Link
                  to={check.fixTo}
                  className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
                >
                  {tr("hw_fix_open")}
                </Link>
              </>
            )}
          </p>
        )}
      </div>
    </li>
  );
}

/** Whether /data/GoldHEN is there: null while not known (no helper, or the PS4 did not say). */
function useGoldhen(addr: string, enabled: boolean): { value: boolean | null; recheck: () => void } {
  const [value, setValue] = useState<boolean | null>(null);
  const [n, setN] = useState(0);
  useEffect(() => {
    setValue(null);
    if (!enabled) return;
    let stopped = false;
    statPath(addr, "/data/GoldHEN", { quiet: true })
      .then((e) => !stopped && setValue(e.kind === "dir"))
      .catch((e) => {
        if (stopped) return;
        setValue(e instanceof EngineError && e.reason === "not_found" ? false : null);
      });
    return () => {
      stopped = true;
    };
  }, [addr, enabled, n]);
  const recheck = useCallback(() => setN((x) => x + 1), []);
  return { value, recheck };
}

/** How far the PS4's clock is from this computer's (seconds): null while not known, undefined
 *  when this helper cannot say (no line in the health list then). */
function useClockOffset(addr: string, enabled: boolean): { value: number | null | undefined; recheck: () => void } {
  const [value, setValue] = useState<number | null | undefined>(null);
  const [n, setN] = useState(0);
  useEffect(() => {
    setValue(null);
    if (!enabled) return;
    let stopped = false;
    getConsoleClock(addr, { quiet: true })
      .then((c) => !stopped && setValue(c.offsetS))
      .catch((e) => {
        if (!stopped) setValue(needsNewerHelper(e) ? undefined : null);
      });
    return () => {
      stopped = true;
    };
  }, [addr, enabled, n]);
  const recheck = useCallback(() => setN((x) => x + 1), []);
  return { value, recheck };
}

/** The temperatures, read every 5 s while the screen is open and visible; the history stays here
 *  only (it starts again each time the screen opens). */
function Temperatures({ addr, enabled }: { addr: string; enabled: boolean }) {
  const tr = useTr();
  const [history, setHistory] = useState<TempSample[]>([]);
  const [unsupported, setUnsupported] = useState(false);
  // The helper answered, but with no temperature at all (this PS4 doesn't report them).
  const [noTemps, setNoTemps] = useState(false);

  useEffect(() => {
    setHistory([]);
    setUnsupported(false);
    setNoTemps(false);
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
