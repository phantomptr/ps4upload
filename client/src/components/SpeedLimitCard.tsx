import { useEffect, useRef, useState, type FormEvent } from "react";
import { Gauge, Loader2 } from "lucide-react";
import { getTransferSettings, setTransferSettings } from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { errorText } from "../lib/errorText";
import { logAction } from "../lib/appLog";
import { parseLimit } from "../lib/transferControls";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-28 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** Activity: the upload speed limit as a card of its own. */
export function SpeedLimitCard() {
  const tr = useTr();
  return (
    <Card title={tr("speed_limit_title")}>
      <SpeedLimit />
    </Card>
  );
}

/** The upload speed limit, kept by the engine for every app that uses it. */
export function SpeedLimit() {
  const tr = useTr();
  const [value, setValue] = useState("");
  const [saved, setSaved] = useState<number | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  /** What the field was last filled with: anything else in it was typed, and stays. */
  const filled = useRef("");
  useEffect(() => {
    let gone = false;
    getTransferSettings({ quiet: true })
      .then((s) => {
        if (gone) return;
        setSaved(s.bandwidthCapMbps);
        const [was, now] = [filled.current, s.bandwidthCapMbps === null ? "" : String(s.bandwidthCapMbps)];
        filled.current = now;
        setValue((v) => (v === was ? now : v));
      })
      .catch(() => {
        if (!gone) setSaved(null);
      });
    return () => {
      gone = true;
    };
  }, []);

  const parsed = parseLimit(value);
  const save = async (e: FormEvent) => {
    e.preventDefault();
    if (parsed === undefined) return;
    setBusy(true);
    setError(null);
    try {
      const s = await setTransferSettings(parsed);
      setSaved(s.bandwidthCapMbps);
      filled.current = s.bandwidthCapMbps === null ? "" : String(s.bandwidthCapMbps);
      setValue(filled.current);
      logAction(`transfers: speed limit ${s.bandwidthCapMbps ?? "none"}`);
    } catch (err) {
      setError(errorText(tr, err));
    } finally {
      setBusy(false);
    }
  };

  return (
      <form onSubmit={(e) => void save(e)} className="flex flex-col gap-2">
        <div className="flex flex-wrap items-end gap-2">
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">{tr("speed_limit_label")}</span>
            <input
              className={fieldClass}
              inputMode="decimal"
              value={value}
              onChange={(e) => setValue(e.target.value)}
              placeholder={tr("speed_limit_none")}
              aria-invalid={parsed === undefined}
              dir="ltr"
            />
          </label>
          <Button type="submit" disabled={busy || parsed === undefined || parsed === saved}>
            {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Gauge className="h-4 w-4" aria-hidden />}
            {tr("speed_limit_save")}
          </Button>
        </div>
        <p className="text-xs text-[var(--color-muted)]">
          {saved ? tr("speed_limit_now", { mbps: saved }) : tr("speed_limit_off")} {tr("speed_limit_hint")}
        </p>
        {parsed === undefined && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {tr("speed_limit_bad")}
          </p>
        )}
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
      </form>
  );
}
