/**
 * nexHEN on this PS4 (github.com/ItsJokerZz/nexHEN): shown where the PS4 is set up once its
 * folder is there. One switch: start PS4Upload's helper with nexHEN at every boot (its
 * payloads.ini `?autoload`), so it no longer has to be sent after each start.
 */
import { useEffect, useState } from "react";
import { getNexhen, setNexhenAutoload, type NexhenState } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Toggle } from "./Toggle";

export interface Nexhen {
  /** null until read. */
  state: NexhenState | null;
  busy: boolean;
  error: string;
  /** Start the helper with nexHEN at every boot, or not. */
  change: (on: boolean) => Promise<void>;
}

/** nexHEN on the PS4 at `addr`, read once its helper answers. */
export function useNexhen(addr: string, ready: boolean): Nexhen {
  const tr = useTr();
  const [state, setState] = useState<NexhenState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!ready) return;
    let gone = false;
    getNexhen(addr, { quiet: true }).then(
      (s) => {
        if (!gone) setState(s);
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr, ready]);

  const change = async (on: boolean) => {
    const before = state;
    if (!before) return;
    // The switch moves at once; it goes back if the PS4 says no.
    setState({ ...before, autoload: on });
    setBusy(true);
    setError("");
    logAction(`nexHEN autoload of the helper: ${on}`);
    try {
      setState(await setNexhenAutoload(addr, on));
    } catch (e) {
      setState(before);
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  return { state, busy, error, change };
}

export function NexhenLine({ addr, ready }: { addr: string; ready: boolean }) {
  return <NexhenView nexhen={useNexhen(addr, ready)} />;
}

/** The line itself, for a place that reads nexHEN's state for more than this. */
export function NexhenView({ nexhen: { state, busy, error, change } }: { nexhen: Nexhen }) {
  const tr = useTr();
  if (!state?.installed) return null;
  return (
    <div className="flex flex-col gap-1.5 rounded-[var(--radius-field)] border border-[var(--glass-edge)] p-3 text-sm" data-testid="nexhen-line">
      <span className="font-medium">
        {tr(state.running ? "nexhen_running" : "nexhen_installed")}
      </span>
      <Toggle
        checked={state.autoload}
        disabled={busy}
        onChange={(on) => void change(on)}
        label={tr("nexhen_autoload")}
        hint={tr("nexhen_autoload_hint")}
        testId="nexhen-autoload"
      />
      {error && <span className="error-text text-xs text-[var(--color-bad)]">{error}</span>}
    </div>
  );
}
