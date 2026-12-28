/**
 * Connection › Health: the common problems the app can check for on the PS4 picked (each with
 * what to do about it), and the check of the network between this computer and the PS4 with a
 * speed test.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { CheckCircle2, CircleDashed, Loader2, RefreshCw, Stethoscope, Trash2, TriangleAlert, Wrench, XCircle } from "lucide-react";
import {
  EngineError,
  fixGamesHealth,
  getConsoleClock,
  healthJunk,
  needsNewerHelper,
  statPath,
  syncConsoleClock,
  type JunkFile,
} from "../api/engine";
import { Button } from "../components";
import { Card, PageHeader } from "../components/Card";
import { Dialog } from "../components/Dialog";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { useFormatDate } from "../lib/formatDate";
import { NetworkCard } from "../components/NetworkCard";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { LOW_SPACE_BYTES, NEARLY_FULL_PCT, driveRows } from "../lib/drives";
import { healthChecks, type CheckTone, type HealthCheck, type HealthFixAction } from "../lib/hardware";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { helperState, useConsoleStatus } from "../lib/useConsoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { keepHealth, keptHealth, keptProblems, type KeptHealth } from "../state/keptHealth";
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
  const junk = useJunk(ps4.addr, reads);
  const [fixing, setFixing] = useState<HealthFixAction | null>(null);
  const [note, setNote] = useState<{ tone: "good" | "bad"; text: string } | null>(null);
  // Leftover files are listed before anything is deleted: the list shown is what goes.
  const [junkShown, setJunkShown] = useState<JunkFile[] | null>(null);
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
    junk: junk.value === undefined ? undefined : junk.value && { count: junk.value.files.length, size: formatBytes(junk.value.totalBytes) },
  });

  // Kept once whole, for when the PS4 is off or has crashed: until it answers again, the page shows
  // what this check said and when.
  const said = JSON.stringify(checks);
  useEffect(() => keepHealth(ps4.addr, JSON.parse(said) as HealthCheck[]), [ps4.addr, said]);
  const away = status.state !== "checking" && !helper.up;
  const last = useMemo(() => (away ? keptHealth(ps4.addr) : null), [away, ps4.addr]);

  const onFix = async (action: HealthFixAction) => {
    setNote(null);
    if (action === "clean_junk") {
      // What is there now, not what the check saw a while ago.
      setFixing(action);
      try {
        const now = await healthJunk(ps4.addr);
        setJunkShown(now.files);
      } catch (e) {
        setNote({ tone: "bad", text: errorText(tr, e) });
      } finally {
        setFixing(null);
      }
      return;
    }
    setFixing(action);
    try {
      await syncConsoleClock(ps4.addr);
      logAction(`health: set the PS4's clock to this computer's`);
      setNote({ tone: "good", text: tr("health_fix_done") });
      clock.recheck();
    } catch (e) {
      setNote({ tone: "bad", text: errorText(tr, e) });
    } finally {
      setFixing(null);
    }
  };

  const deleteJunk = async (files: JunkFile[]) => {
    setJunkShown(null);
    setFixing("clean_junk");
    try {
      const { failed } = await fixGamesHealth(
        ps4.addr,
        files.map((f) => f.id),
      );
      const done = files.length - failed.size;
      logAction(`health: deleting ${done} leftover file(s)`);
      setNote(
        failed.size > 0
          ? { tone: "bad", text: tr("health_junk_some_failed", { done, failed: failed.size }) }
          : { tone: "good", text: tr("health_junk_deleted", { count: done }) },
      );
    } catch (e) {
      setNote({ tone: "bad", text: errorText(tr, e) });
    } finally {
      setFixing(null);
      junk.recheck();
    }
  };

  return (
    <div className="grid gap-4 lg:grid-cols-2">
      {last && <LastCheck kept={last} />}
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
              junk.recheck();
            }}
          >
            <RefreshCw className="h-4 w-4" aria-hidden />
            {tr("check_again")}
          </Button>
        }
      >
        <p className="text-xs text-[var(--color-muted)]">{tr("hw_health_about")}</p>
        {note && (
          <p role={note.tone === "bad" ? "alert" : "status"} className={`text-sm ${note.tone === "bad" ? "text-[var(--color-bad)]" : "text-[var(--color-good)]"}`}>
            {note.text}
          </p>
        )}
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {checks.map((c) => (
            <CheckRow key={c.id} check={c} busy={!!c.action && fixing === c.action} onFix={(a) => void onFix(a)} />
          ))}
        </ul>
      </Card>
      {junkShown && <JunkDialog files={junkShown} onClose={() => setJunkShown(null)} onDelete={() => void deleteJunk(junkShown)} />}

      <div id="network-card" className="scroll-mt-4 lg:col-span-2">
        <NetworkCard addr={ps4.addr} ready={reads} />
      </div>
    </div>
  );
}

/** The last whole check, while the PS4 does not answer: what needed attention then. */
function LastCheck({ kept }: { kept: KeptHealth }) {
  const tr = useTr();
  const formatDate = useFormatDate();
  const problems = keptProblems(kept);
  return (
    <Card className="lg:col-span-2" title={tr("health_last_check", { when: formatDate(kept.at) })}>
      {problems.length === 0 ? (
        <p className="text-sm">{tr("health_all_good")}</p>
      ) : (
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {problems.map((c) => (
            <CheckRow key={c.id} check={c} busy={false} onFix={() => undefined} />
          ))}
        </ul>
      )}
    </Card>
  );
}

const TONE_ICON: Record<CheckTone, { Icon: typeof CheckCircle2; color: string }> = {
  good: { Icon: CheckCircle2, color: "text-[var(--color-good)]" },
  warn: { Icon: TriangleAlert, color: "text-[var(--color-warn)]" },
  bad: { Icon: XCircle, color: "text-[var(--color-bad)]" },
  idle: { Icon: CircleDashed, color: "text-[var(--color-muted)]" },
};

function CheckRow({ check, busy, onFix }: { check: HealthCheck; busy: boolean; onFix: (a: HealthFixAction) => void }) {
  const tr = useTr();
  const { Icon, color } = TONE_ICON[check.tone];
  const action = check.action;
  return (
    <li className="flex gap-3 py-3" data-testid={`health-check-${check.id}`}>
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
      {action && (
        <Button size="sm" className="shrink-0 self-start" disabled={busy} onClick={() => onFix(action)} data-testid={`health-fix-${check.id}`}>
          {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Wrench className="h-3.5 w-3.5" aria-hidden />}
          {busy ? tr("health_fixing") : tr("health_fix")}
        </Button>
      )}
    </li>
  );
}

/** The leftover files, listed before anything is deleted. */
function JunkDialog({ files, onClose, onDelete }: { files: JunkFile[]; onClose: () => void; onDelete: () => void }) {
  const tr = useTr();
  const total = files.reduce((n, f) => n + f.size, 0);
  return (
    <Dialog
      title={tr("health_junk_title")}
      onClose={onClose}
      footer={
        <div className="flex flex-wrap items-center justify-between gap-3">
          <span className="text-xs text-[var(--color-muted)]">
            {files.length > 0 ? tr("health_junk_total", { count: files.length, size: formatBytes(total) }) : ""}
          </span>
          <div className="flex gap-2">
            <Button onClick={onClose}>{tr("cancel")}</Button>
            <Button variant="danger" disabled={files.length === 0} onClick={onDelete} data-testid="health-junk-delete">
              <Trash2 className="h-4 w-4" aria-hidden />
              {tr("health_junk_delete")}
            </Button>
          </div>
        </div>
      }
    >
      <p className="text-sm text-[var(--color-muted)]">{tr("health_junk_explain")}</p>
      <ul className="mt-3 max-h-64 overflow-auto rounded-[var(--radius-field)] border border-[var(--color-border)]" data-testid="health-junk-list">
        {files.length > 0 ? (
          files.map((f) => (
            <li key={f.id} className="flex items-center justify-between gap-3 border-b border-[var(--color-border)] px-3 py-2 text-xs last:border-b-0">
              <code className="min-w-0 break-all font-mono" dir="ltr">
                {f.path}
              </code>
              <span className="shrink-0 text-[var(--color-muted)]">{formatBytes(f.size)}</span>
            </li>
          ))
        ) : (
          <li className="px-3 py-4 text-xs text-[var(--color-muted)]">{tr("health_junk_none")}</li>
        )}
      </ul>
    </Dialog>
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

/** The leftover files: undefined until the helper can be asked, null while not known. */
function useJunk(addr: string, enabled: boolean): { value: { files: JunkFile[]; totalBytes: number } | null | undefined; recheck: () => void } {
  const [value, setValue] = useState<{ files: JunkFile[]; totalBytes: number } | null | undefined>(undefined);
  const [n, setN] = useState(0);
  useEffect(() => {
    if (!enabled) {
      setValue(undefined);
      return;
    }
    setValue(null);
    let stopped = false;
    healthJunk(addr, { quiet: true })
      .then((v) => !stopped && setValue(v))
      .catch(() => !stopped && setValue(null));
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
