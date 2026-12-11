import { useEffect, useState } from "react";

import { getFanThreshold, type FanThreshold } from "../../../api/engine";
import { Spinner } from "../../../components";
import { useTemps } from "../../../lib/useTemps";
import { useTr } from "../../../state/lang";

/** How long the first reading is waited for before the tab says there is none. */
const FIRST_READING_MS = 8000;

/** The Console tab: the PS4's temperatures (read only while it is open) and what its fan works
 *  to. */
export function ConsoleTab({ host }: { host: string | null }) {
  const tr = useTr();
  const t = useTemps(host ?? undefined, !!host);
  const [late, setLate] = useState(false);
  const [fan, setFan] = useState<FanThreshold | null>(null);

  useEffect(() => {
    const timer = window.setTimeout(() => setLate(true), FIRST_READING_MS);
    return () => window.clearTimeout(timer);
  }, []);
  useEffect(() => {
    if (!host) return;
    let live = true;
    getFanThreshold(host)
      .then((f) => live && setFan(f))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [host]);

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
          {target !== null && row(tr("rp_console_fan_target", undefined, "Fan works to"), degrees(target), "rp-console-fan-target")}
        </section>
      ) : late ? (
        <p className="py-4 text-white/70">—</p>
      ) : (
        <div className="flex justify-center py-3">
          <Spinner size={16} />
        </div>
      )}
    </div>
  );
}
