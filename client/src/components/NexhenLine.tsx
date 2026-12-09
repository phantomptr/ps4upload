/**
 * nexHEN on this PS4 (github.com/ItsJokerZz/nexHEN): shown on the PS4's Connection card once its
 * folder is there. One switch: start PS4Upload's helper with nexHEN at every boot (its
 * payloads.ini `?autoload`), so it no longer has to be sent after each start.
 */
import { useEffect, useState } from "react";
import { getNexhen, setNexhenAutoload, type NexhenState } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Toggle } from "./Toggle";

export function NexhenLine({ addr, ready }: { addr: string; ready: boolean }) {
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
  if (!state?.installed) return null;

  const change = async (on: boolean) => {
    const before = state;
    // The switch moves at once; it goes back if the PS4 says no.
    setState({ ...state, autoload: on });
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
