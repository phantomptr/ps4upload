/**
 * Connection › Health: the common problems the app can check for on the PS4 picked (each with
 * what to do about it), and the check of the network between this computer and the PS4 with a
 * speed test.
 */
import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { CheckCircle2, CircleDashed, RefreshCw, Stethoscope, TriangleAlert, XCircle } from "lucide-react";
import { EngineError, getConsoleClock, needsNewerHelper, statPath } from "../api/engine";
import { Button } from "../components";
import { Card, PageHeader } from "../components/Card";
import { NetworkCard } from "../components/NetworkCard";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { LOW_SPACE_BYTES, NEARLY_FULL_PCT, driveRows } from "../lib/drives";
import { healthChecks, type CheckTone, type HealthCheck } from "../lib/hardware";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { helperState, useConsoleStatus } from "../lib/useConsoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export default function Health() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("connect_tab_health")} icon={Stethoscope} description={tr("health_intro")} help="connect" />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <HealthView key={ps4.addr} ps4={ps4} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function HealthView({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const engine = useEngineVersion(15000);
  const engineVersion = engine.state === "up" ? engine.version : undefined;
  const { status, volumes, refresh } = useConsoleStatus(ps4.addr);
  const helper = helperState(status, engineVersion);
  const reads = helper.up && !helper.needsPairing;
  const savedPort = usePayloadsStore((s) => s.ports[ps4.addr] ?? null);
  const goldhen = useGoldhen(ps4.addr, reads);
  const clock = useClockOffset(ps4.addr, reads);
  const rows = volumes ? driveRows(volumes) : [];
  const internal = rows.find((r) => r.kind === "internal");
  const checks = healthChecks({
    helper: status.state === "done" ? helper : status.state === "error" ? { up: false, needsPairing: false } : null,
    engineVersion,
    internalFree: internal && internal.total > 0 ? internal.free : null,
    lowSpaceBytes: LOW_SPACE_BYTES,
    internalUsedPct: internal?.usedPct,
    nearlyFullPct: NEARLY_FULL_PCT,
    goldhen: goldhen.value,
    savedPort,
    defaultPort: ELF_LOADER_PORT,
    clockOffsetS: clock.value,
  });

  return (
    <div className="grid gap-4 lg:grid-cols-2">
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
