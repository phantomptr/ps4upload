import { useCallback, useEffect, useState } from "react";
import { Fan, Loader2, RotateCcw, TriangleAlert } from "lucide-react";
import { getFanThreshold, getNexhen, needsNewerHelper, resetFanThreshold, setFanThreshold, type FanThreshold as FanState } from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { Dialog } from "./Dialog";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";

/** The temperature at which the PS4's fan speeds up: a slider in the safe range, Apply (after a
 *  confirm) and back to the PS4's own setting. */
export function FanThreshold({ addr }: { addr: string }) {
  const tr = useTr();
  const [state, setState] = useState<FanState | null>(null);
  const [value, setValue] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [ask, setAsk] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [unsupported, setUnsupported] = useState(false);

  const load = useCallback(async () => {
    try {
      const s = await getFanThreshold(addr, { quiet: true });
      setState(s);
      setValue((v) => v ?? s.saved ?? s.ps4 ?? s.default);
    } catch (e) {
      if (needsNewerHelper(e)) setUnsupported(true);
      else setError(errorText(tr, e));
    }
  }, [addr, tr]);

  useEffect(() => {
    void load();
  }, [load]);

  // nexHEN's own fan target, when it runs with one: the two keep overwriting each other.
  const [nexhen, setNexhen] = useState<number | null>(null);
  useEffect(() => {
    let gone = false;
    setNexhen(null);
    getNexhen(addr, { quiet: true }).then(
      (n) => !gone && setNexhen(n.running ? (n.fanTarget ?? null) : null),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);

  const run = async (what: "apply" | "default") => {
    setBusy(true);
    setError(null);
    setNotice(null);
    setAsk(false);
    try {
      if (what === "apply" && value !== null) {
        logAction(`fan: threshold ${value} C`);
        await setFanThreshold(addr, value);
        setNotice(tr("fan_applied", { c: value }));
      } else {
        logAction("fan: back to the PS4's own threshold");
        await resetFanThreshold(addr);
        setValue(state?.default ?? 79);
        setNotice(tr("fan_reset_done"));
      }
      await load();
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const min = state?.min ?? 60;
  const max = state?.max ?? 79;
  return (
    <Card className="lg:col-span-2" title={tr("fan_title")} icon={Fan}>
      {unsupported ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("fan_unsupported")}</p>
      ) : (
        <div className="flex flex-col gap-3 text-sm">
          <p>{tr("fan_warning")}</p>
          {state && (
            <p className="text-[var(--color-muted)]">
              {state.saved !== null ? tr("fan_saved", { c: state.saved }) : tr("fan_none_saved", { c: state.default })}
              {state.ps4 !== null && ` ${tr("fan_ps4_says", { c: state.ps4 })}`}
            </p>
          )}
          <label className="flex flex-col gap-1">
            <span className="flex items-center gap-2 font-medium">
              <Fan className="h-4 w-4" aria-hidden />
              {tr("fan_slider", { c: value ?? "—" })}
            </span>
            <input
              type="range"
              min={min}
              max={max}
              step={1}
              value={value ?? max}
              disabled={!state || busy}
              onChange={(e) => setValue(Number(e.target.value))}
              aria-valuetext={`${value ?? max} °C`}
              className="accent-[var(--color-accent)]"
            />
            <span className="flex justify-between text-xs text-[var(--color-muted)]">
              <span dir="ltr">{min} °C</span>
              <span dir="ltr">{max} °C</span>
            </span>
          </label>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" disabled={!state || busy || value === null} onClick={() => setAsk(true)}>
              {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
              {tr("fan_apply")}
            </Button>
            <Button disabled={!state || busy} onClick={() => void run("default")}>
              <RotateCcw className="h-4 w-4" aria-hidden />
              {tr("fan_reset", { c: state?.default ?? 79 })}
            </Button>
          </div>
          <p className="text-xs text-[var(--color-muted)]">{tr("fan_reapply_hint")}</p>
          {nexhen !== null && (
            <p className="flex items-start gap-2 text-xs text-[var(--color-warn)]" data-testid="fan-nexhen">
              <TriangleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
              {tr("fan_nexhen", { c: nexhen })}
            </p>
          )}
          {notice && <p className="text-[var(--color-good)]">{notice}</p>}
          {error && (
            <p role="alert" className="error-text text-[var(--color-bad)]">
              {error}
            </p>
          )}
        </div>
      )}
      {ask && value !== null && (
        <Dialog title={tr("fan_confirm_title", { c: value })} onClose={() => setAsk(false)}>
          <p className="text-sm">{tr("fan_warning")}</p>
          <p className="mt-2 text-xs text-[var(--color-muted)]">{tr("fan_untested")}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setAsk(false)}>{tr("cancel")}</Button>
            <Button variant="primary" onClick={() => void run("apply")}>
              {tr("fan_apply")}
            </Button>
          </div>
        </Dialog>
      )}
    </Card>
  );
}
