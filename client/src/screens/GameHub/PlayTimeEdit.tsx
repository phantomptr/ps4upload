import { useState } from "react";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { errorText } from "../../lib/errorText";
import { playedFor } from "../../lib/playedFor";
import { typedSeconds } from "../../lib/typedSeconds";
import { saveKeptTotal } from "../../state/keptPlay";
import { useTr } from "../../state/lang";

/** Sets how long a game was played on this PS4 altogether, for what was played before PS4Upload counted. */
export function PlayTimeEdit({
  addr,
  titleId,
  shown,
  counted,
  onClose,
}: {
  addr: string;
  titleId: string;
  shown: number;
  /** What was counted, when another time was set: offered back. */
  counted: number | null;
  onClose: () => void;
}) {
  const tr = useTr();
  const [hours, setHours] = useState(String(Math.floor(shown / 3600)));
  const [minutes, setMinutes] = useState(String(Math.floor((shown % 3600) / 60)));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const typed = typedSeconds(hours, minutes);

  const save = async (secs: number | null) => {
    setSaving(true);
    setError(null);
    try {
      await saveKeptTotal(addr, titleId, secs);
      onClose();
    } catch (e) {
      setError(errorText(tr, e));
      setSaving(false);
    }
  };
  const field = (label: string, value: string, set: (v: string) => void, max: number) => (
    <label className="flex min-w-0 flex-col gap-1 text-sm">
      <span>{label}</span>
      <input className="min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]" inputMode="numeric" maxLength={max} value={value} onChange={(e) => set(e.target.value)} dir="ltr" />
    </label>
  );
  return (
    <Dialog title={tr("play_card_title")} onClose={onClose}>
      <form
        className="flex flex-col gap-4"
        data-testid="play-time-edit"
        onSubmit={(e) => {
          e.preventDefault();
          if (typed !== null && !saving) void save(typed);
        }}
      >
        <div className="grid grid-cols-2 gap-3">
          {field(tr("play_total_hours"), hours, setHours, 6)}
          {field(tr("play_total_minutes"), minutes, setMinutes, 2)}
        </div>
        <p className="text-sm text-[var(--color-muted)]">{tr("play_total_note")}</p>
        {counted !== null && (
          <Button type="button" size="sm" className="self-start" disabled={saving} onClick={() => void save(null)}>
            {tr("play_total_counted", { time: playedFor(counted) })}
          </Button>
        )}
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button type="button" onClick={onClose}>
            {tr("cancel")}
          </Button>
          <Button type="submit" variant="primary" disabled={typed === null} loading={saving}>
            {tr("save")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
