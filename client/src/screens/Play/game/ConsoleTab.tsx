import { useEffect, useState } from "react";
import { Fan } from "lucide-react";

import { getFanThreshold, type FanThreshold } from "../../../api/engine";
import { Spinner, Toggle } from "../../../components";
import { errorText } from "../../../lib/errorText";
import { useTemps } from "../../../lib/useTemps";
import { useFanBoost } from "../../../state/fanBoost";
import { useTr } from "../../../state/lang";

/** How long the first reading is waited for before the tab says there is none. */
const FIRST_READING_MS = 8000;

const clock = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/** The Console tab: the PS4's temperatures (read only while it is open), what its fan works to,
 *  and fan boost. */
export function ConsoleTab({ host }: { host: string | null }) {
  const tr = useTr();
  const t = useTemps(host ?? undefined, !!host);
  const [late, setLate] = useState(false);
  const [fan, setFan] = useState<FanThreshold | null>(null);

  useEffect(() => {
    const timer = window.setTimeout(() => setLate(true), FIRST_READING_MS);
    return () => window.clearTimeout(timer);
  }, []);
  const boost = useFanBoost((s) => (s.boost && s.boost.host === host ? s.boost : null));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Read again when a boost starts or ends: it changes what the fan works to.
  useEffect(() => {
    if (!host || busy) return;
    let live = true;
    getFanThreshold(host)
      .then((f) => live && setFan(f))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [host, busy]);

  const setBoost = async (on: boolean) => {
    if (!host) return;
    setBusy(true);
    setError(null);
    try {
      if (on) await useFanBoost.getState().start(host);
      else await useFanBoost.getState().stop();
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const row = (label: string, v: string, testId: string) => (
    <div className="flex items-center justify-between py-1" data-testid={testId}>
      <span className="text-white/70">{label}</span>
      <span className="font-mono tabular-nums">{v}</span>
    </div>
  );
  const degrees = (v: number | null) => (v !== null && v > 0 ? `${v} °C` : "—");
  const target = fan?.ps4 ?? fan?.saved ?? null;

  return (
    <div className="space-y-4 py-1" data-testid="rp-game-console">
      {t ? (
        <section>
          {row(tr("rp_console_cpu", undefined, "CPU"), degrees(t.cpu), "rp-console-cpu")}
          {row(tr("rp_console_soc", undefined, "System chip"), degrees(t.soc), "rp-console-soc")}
          {fan &&
            row(
              tr("rp_console_fan_target", undefined, "Fan works to"),
              target !== null ? degrees(target) : tr("rp_console_fan_own", undefined, "the console's own setting"),
              "rp-console-fan-target",
            )}
        </section>
      ) : late ? (
        <p className="py-4 text-white/70">—</p>
      ) : (
        <div className="flex justify-center py-3">
          <Spinner size={16} />
        </div>
      )}
      <section className="space-y-1">
        <div className="flex items-center gap-2">
          <Fan size={16} className="shrink-0 text-white/70" aria-hidden />
          <Toggle
            className="min-w-0 flex-1"
            checked={!!boost}
            disabled={busy || !fan || !host}
            onChange={(v) => void setBoost(v)}
            label={tr("rp_console_boost", undefined, "Fan boost")}
            hint={
              boost
                ? tr(
                    "rp_console_boost_until",
                    { c: boost.c, time: clock(boost.until) },
                    `Keeping it at ${boost.c} °C until ${clock(boost.until)}, or until the stream ends.`,
                  )
                : tr(
                    "rp_console_boost_hint",
                    { c: fan?.min ?? 60 },
                    `Louder and cooler for 30 minutes: the fan works to keep the console at ${fan?.min ?? 60} °C. It goes back by itself when the stream ends.`,
                  )
            }
            testId="rp-console-boost"
          />
        </div>
        {error && (
          <p className="text-xs text-amber-300" role="alert" data-testid="rp-console-boost-error">
            {error}
          </p>
        )}
      </section>
    </div>
  );
}
