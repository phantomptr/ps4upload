/**
 * Console's smaller cards: the PS4's clock, its network interfaces, its own counters, its disc
 * drive and beeper. Each needs a helper from 0.0.16 on, and says so. Not tested on a PS4 yet.
 */
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { Battery, Bell, CalendarClock, Disc3, Network, Power, RefreshCw } from "lucide-react";
import { getConsoleClock, needsNewerHelper } from "../api/engine";
import { getInterfaces, getTelemetry, peripheral, syncClock, type NetInterface, type PeripheralAction, type Telemetry } from "../api/consoleHw";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatDuration } from "../lib/format";
import { formatNumber, useFormatDate } from "../lib/formatDate";
import { useLangStore, useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";

type Tr = ReturnType<typeof useTr>;

/** A failure in words: what this helper cannot do is not called an error of the PS4's. */
function words(tr: Tr, e: unknown): string {
  return needsNewerHelper(e) ? tr("err_unsupported") : errorText(tr, e);
}

function Failed({ text }: { text: string | null }) {
  return text ? (
    <p role="alert" className="error-text mt-2 text-sm text-[var(--color-bad)]">
      {text}
    </p>
  ) : null;
}

function Rows({ rows }: { rows: [string, ReactNode][] }) {
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
      {rows.map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-[var(--color-muted)]">{k}</dt>
          <dd className="tabular-nums">{v}</dd>
        </div>
      ))}
    </dl>
  );
}

function RefreshButton({ onClick, loading }: { onClick: () => void; loading: boolean }) {
  const tr = useTr();
  return (
    <Button variant="ghost" size="sm" loading={loading} onClick={onClick} leftIcon={<RefreshCw size={11} aria-hidden />}>
      {tr("refresh")}
    </Button>
  );
}

/** Reads `load` when the card shows and on Refresh; what fails is said under it. */
function useRead<T>(load: () => Promise<T>) {
  const tr = useTr();
  const [data, setData] = useState<T | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [old, setOld] = useState(false);
  const read = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setData(await load());
    } catch (e) {
      setOld(needsNewerHelper(e));
      setError(words(tr, e));
    } finally {
      setLoading(false);
    }
  }, [load, tr]);
  return { data, loading, error, old, read };
}

/** The PS4's clock beside this computer's, and Set clock after asking. */
export function SystemTimeCard({ addr }: { addr: string }) {
  const tr = useTr();
  const date = useFormatDate();
  const { confirm, dialog } = useConfirm();
  const { data: clock, read } = useRead(useCallback(() => getConsoleClock(addr, { quiet: true }), [addr]));
  const [now, setNow] = useState(() => Date.now());
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  useEffect(() => {
    void read();
    const poll = setInterval(() => document.visibilityState === "visible" && void read(), 30_000);
    const tick = setInterval(() => setNow(Date.now()), 1000);
    return () => {
      clearInterval(poll);
      clearInterval(tick);
    };
  }, [read]);
  const sync = async () => {
    if (!(await confirm({ title: tr("hardware_systime_sync"), body: tr("hardware_systime_confirm"), confirmLabel: tr("hardware_systime_confirm_yes"), danger: true }))) return;
    logAction("set the PS4's clock");
    setBusy(true);
    setNote(null);
    try {
      await syncClock(addr);
      setNote({ ok: true, text: tr("hardware_systime_synced") });
      await read();
    } catch (e) {
      setNote({ ok: false, text: words(tr, e) });
    } finally {
      setBusy(false);
    }
  };
  if (!clock) return null;
  return (
    <Card title={tr("hardware_systime_title")} icon={CalendarClock}>
      {dialog}
      <Rows
        rows={[
          [tr("hardware_systime_ps4"), date(now + clock.offsetS * 1000)],
          [tr("hardware_systime_pc"), date(now)],
          [
            tr("hardware_systime_drift"),
            <span className={clock.off ? "text-[var(--color-warn)]" : undefined} title={tr("hardware_systime_drift_hint")}>
              {clock.offsetS > 0 ? "+" : ""}
              {clock.offsetS} s
            </span>,
          ],
        ]}
      />
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <Button size="sm" loading={busy} onClick={() => void sync()}>
          {tr("hardware_systime_sync")}
        </Button>
        <span className="text-xs text-[var(--color-muted)]">{tr("np_untested")}</span>
      </div>
      {note?.ok && (
        <p role="status" className="mt-2 text-sm text-[var(--color-good)]">
          {note.text}
        </p>
      )}
      <Failed text={note && !note.ok ? note.text : null} />
    </Card>
  );
}

/** The PS4's network interfaces. Nothing where the helper does not list them. */
export function NetworkInterfacesCard({ addr }: { addr: string }) {
  const tr = useTr();
  const { data, loading, error, old, read } = useRead<NetInterface[]>(useCallback(() => getInterfaces(addr, { quiet: true }), [addr]));
  useEffect(() => void read(), [read]);
  if (old || (!data && !error)) return null;
  return (
    <Card title={tr("network_panel_title")} icon={Network} actions={<RefreshButton loading={loading} onClick={() => void read()} />}>
      {data?.length === 0 && <p className="text-sm text-[var(--color-muted)]">{tr("network_panel_empty")}</p>}
      {data && data.length > 0 && (
        <div className="overflow-x-auto" dir="ltr">
          <table className="w-full min-w-[26rem] text-xs">
            <thead className="text-[var(--color-muted)]">
              <tr>
                {["network_panel_name", "network_panel_ipv4", "network_panel_mac", "network_panel_mtu"].map((k) => (
                  <th key={k} className="px-1 py-0.5 text-start font-medium">
                    {tr(k)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {data.map((i) => (
                <tr key={i.name} className={`border-t border-[var(--color-border)] font-mono ${i.up ? "" : "text-[var(--color-muted)]"}`}>
                  <td className="px-1 py-0.5">{i.name}</td>
                  <td className="px-1 py-0.5">{i.ipv4}</td>
                  <td className="px-1 py-0.5">{i.mac}</td>
                  <td className="px-1 py-0.5 tabular-nums">{i.mtu || ""}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Failed text={error} />
    </Card>
  );
}

/** More starts than a PS4 can have had: a misread counter, not a number to show. */
const CYCLES_MAX = 1_000_000;

/** The PS4's own counters, read when asked: its system calls for them have not run on a PS4 yet. */
export function TelemetryCard({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const { data, loading, error, read } = useRead<Telemetry>(useCallback(() => getTelemetry(addr, { quiet: true }), [addr]));
  const n = (v: number | null) => (v === null ? "—" : formatNumber(v, lang));
  return (
    <Card
      title={tr("power_telemetry_title")}
      icon={Battery}
      actions={
        <Button variant="ghost" size="sm" loading={loading} onClick={() => void read()} leftIcon={<RefreshCw size={11} aria-hidden />}>
          {tr("hardware_read_sensors")}
        </Button>
      }
    >
      {data && (
        <Rows
          rows={[
            [tr("power_telemetry_uptime"), data.operatingSeconds === null ? "—" : formatDuration(data.operatingSeconds)],
            [tr("power_telemetry_cycles"), n(data.bootCycles !== null && data.bootCycles <= CYCLES_MAX ? data.bootCycles : null)],
            [
              tr("power_telemetry_thermal"),
              data.thermalAlerts === null ? "—" : data.thermalAlerts === 0 ? tr("power_telemetry_no_alerts") : `0x${data.thermalAlerts.toString(16)}`,
            ],
            [tr("power_telemetry_powerup"), n(data.powerUpCause)],
          ]}
        />
      )}
      {data && data.status !== "ok" && <p className="mt-3 text-xs text-[var(--color-muted)]">{tr(`power_telemetry_note_${data.status}`)}</p>}
      <p className="mt-3 text-xs text-[var(--color-muted)]">
        {tr("power_telemetry_explainer")} {tr("np_untested")}
      </p>
      <Failed text={error} />
    </Card>
  );
}

/** The disc drive and the beeper. */
export function PeripheralCard({ addr }: { addr: string }) {
  const tr = useTr();
  const [busy, setBusy] = useState<PeripheralAction | null>(null);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const run = async (action: PeripheralAction, label: string) => {
    logAction(`peripheral: ${action}`);
    setBusy(action);
    setNote(null);
    try {
      await peripheral(addr, action);
      // The beeper is heard.
      if (action !== "beep") setNote({ ok: true, text: tr("peripheral_action_done", { action: label }) });
    } catch (e) {
      setNote({ ok: false, text: words(tr, e) });
    } finally {
      setBusy(null);
    }
  };
  const button = (action: PeripheralAction, key: string, icon: ReactNode) => (
    <Button size="sm" loading={busy === action} disabled={busy !== null} leftIcon={icon} onClick={() => void run(action, tr(key))}>
      {tr(key)}
    </Button>
  );
  return (
    <Card title={tr("peripheral_title")} icon={Disc3}>
      <div className="flex flex-wrap gap-2" data-testid="disc-controls">
        {button("eject_disc", "peripheral_eject", <Disc3 size={11} aria-hidden />)}
        {button("bd_power_off", "peripheral_bd_off", <Power size={11} aria-hidden />)}
        {button("bd_power_on", "peripheral_bd_on", <Power size={11} aria-hidden />)}
        {button("beep", "peripheral_beep", <Bell size={11} aria-hidden />)}
      </div>
      <p className="mt-2 text-xs text-[var(--color-muted)]">
        {tr("peripheral_explainer")} {tr("np_untested")}
      </p>
      {note?.ok && (
        <p role="status" className="mt-2 text-sm text-[var(--color-good)]">
          {note.text}
        </p>
      )}
      <Failed text={note && !note.ok ? note.text : null} />
    </Card>
  );
}
