import { useEffect, useState } from "react";
import { getTemps, needsNewerHelper, type Temps } from "../api/engine";
import type { Translator } from "../state/lang";

const EVERY_MS = 10000;

/** The PS4's temperatures, read every 10 s while the page is visible and `enabled` (the helper
 *  answers). null until the first answer, after a failed read, and for an older helper without
 *  them (then it stops asking). */
export function useTemps(addr: string | undefined, enabled: boolean): Temps | null {
  const [temps, setTemps] = useState<Temps | null>(null);

  useEffect(() => {
    setTemps(null);
    if (!addr || !enabled) return;
    let stopped = false;
    let busy = false;
    const timer = setInterval(() => void read(), EVERY_MS);
    const onVisible = () => {
      if (document.visibilityState === "visible") void read();
    };
    const stop = () => {
      stopped = true;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
    async function read() {
      if (stopped || busy || document.visibilityState === "hidden") return;
      busy = true;
      try {
        const t = await getTemps(addr as string);
        if (!stopped) setTemps(t.cpu === null && t.soc === null ? null : t);
      } catch (e) {
        if (stopped) return;
        setTemps(null);
        if (needsNewerHelper(e)) stop();
      } finally {
        busy = false;
      }
    }
    document.addEventListener("visibilitychange", onVisible);
    void read();
    return stop;
  }, [addr, enabled]);

  return temps;
}

/** "CPU 54 °C · SoC 53 °C" (the parts the PS4 told), or "" when it told none. */
export function tempsText(tr: Translator, t: Temps | null): string {
  if (!t) return "";
  return [
    t.cpu !== null ? tr("temp_cpu", { temp: t.cpu }) : "",
    t.soc !== null ? tr("temp_soc", { temp: t.soc }) : "",
  ]
    .filter(Boolean)
    .join(" · ");
}
