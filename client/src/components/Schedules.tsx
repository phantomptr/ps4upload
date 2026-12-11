import { useCallback, useEffect, useState, type FormEvent } from "react";
import { CalendarClock, Loader2, Play, Plus, Trash2, X } from "lucide-react";
import {
  addSchedule,
  listSchedules,
  removeSchedule,
  runSchedule,
  updateSchedule,
  type ScheduleAction,
  type ScheduledTask,
  type ScheduleRepeat,
} from "../api/engine";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";
import { errorText, plainText } from "../lib/errorText";
import { logAction } from "../lib/appLog";
import { ACTIONS, actionKey, formProblem, localInputToMs, runWords, WEEKDAY_KEYS, whenWords } from "../lib/schedules";
import { useConsolesStore } from "../state/consoles";
import { useLangStore, useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const POLL_MS = 10_000;
const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** Tasks the engine runs at a time of day: save backups, a look for leftovers, rest mode,
 *  reminders. */
export function Schedules() {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const lang = useLangStore((s) => s.lang);
  const consoles = useConsolesStore((s) => s.consoles);
  const [tasks, setTasks] = useState<ScheduledTask[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);

  const dateText = useCallback(
    (ms: number) => {
      return formatDate(ms, "datetime", lang);
    },
    [lang],
  );

  const load = useCallback(async () => {
    try {
      setTasks(await listSchedules({ quiet: true }));
      setError(null);
    } catch (e) {
      setError(errorText(tr, e));
    }
  }, [tr]);

  useEffect(() => {
    let gone = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const loop = async () => {
      await load();
      if (!gone) timer = setTimeout(() => void loop(), POLL_MS);
    };
    void loop();
    return () => {
      gone = true;
      if (timer) clearTimeout(timer);
    };
  }, [load]);

  const act = async (job: () => Promise<unknown>, what: string) => {
    setBusy(true);
    try {
      await job();
      logAction(`schedules: ${what}`);
      await load();
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const ps4Name = (addr?: string) =>
    addr ? consoles.find((c) => c.addr === addr)?.name || addr : "";

  return (
    <>
    {dialog}
      <div className="flex flex-col gap-3 text-sm">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <p className="min-w-0 flex-[1_1_16rem] text-xs text-[var(--color-muted)]">{tr("schedules_hint")}</p>
          {!adding && (
            <Button size="sm" onClick={() => setAdding(true)}>
              <Plus className="h-4 w-4" aria-hidden />
              {tr("schedules_add")}
            </Button>
          )}
        </div>
        {adding && (
          <AddTask
            onCancel={() => setAdding(false)}
            onAdd={(f) =>
              void act(async () => {
                await addSchedule(f);
                setAdding(false);
              }, `add ${f.action}`)
            }
            busy={busy}
          />
        )}
        {tasks === null && !error && (
          <p className="flex items-center gap-2 text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
        {tasks && tasks.length === 0 && !adding && (
          <p className="text-[var(--color-muted)]">{tr("schedules_none")}</p>
        )}
        {tasks && tasks.length > 0 && (
          <ul className="flex flex-col gap-2">
            {tasks.map((t) => (
              <li key={t.id} className="flex flex-col gap-1 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="min-w-0 flex-[1_1_12rem]">
                    <p className="font-medium">
                      <CalendarClock className="me-1 inline h-4 w-4 align-text-bottom" aria-hidden />
                      {t.action === "reminder" ? t.label : tr(actionKey(t.action))}
                      {t.addr && <span className="text-[var(--color-muted)]"> · {ps4Name(t.addr)}</span>}
                    </p>
                    <p className="text-xs text-[var(--color-muted)]">
                      {whenWords(t, tr, dateText)}
                      {t.enabled && t.nextMs ? ` · ${tr("schedule_next", { time: dateText(t.nextMs) })}` : ""}
                      {!t.enabled ? ` · ${tr("schedule_off")}` : ""}
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center gap-1">
                    <label className="flex items-center gap-1 text-xs">
                      <input
                        type="checkbox"
                        checked={t.enabled}
                        disabled={busy}
                        onChange={(e) => void act(() => updateSchedule(t.id, { enabled: e.target.checked }), "switch")}
                      />
                      {tr("schedule_on")}
                    </label>
                    <Button variant="ghost" disabled={busy || t.running} onClick={() => void act(() => runSchedule(t.id), "run")}>
                      {t.running ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
                      {tr("schedule_run_now")}
                    </Button>
                    <Button
                      variant="ghost"
                      disabled={busy}
                      onClick={() =>
                        void confirm({
                          title: tr("schedule_remove_title", { name: t.label }),
                          body: tr("schedule_remove_body"),
                          danger: true,
                          confirmLabel: tr("schedule_remove_yes"),
                        }).then((yes) => {
                          if (yes) void act(() => removeSchedule(t.id), "remove");
                        })
                      }
                      aria-label={tr("schedule_remove_name", { name: t.label })}
                    >
                      <Trash2 className="h-4 w-4" aria-hidden />
                    </Button>
                  </div>
                </div>
                {t.last && (
                  <p className={t.last.ok ? "text-xs" : "text-xs text-[var(--color-bad)]"}>
                    {tr("schedule_last", { time: dateText(t.last.atMs) })}{" "}
                    {plainText(tr, runWords(t.action, t.label, t.last))}
                  </p>
                )}
                {t.missedMs && (
                  <p className="flex flex-wrap items-center gap-2 text-xs text-[var(--color-warn)]">
                    {tr("schedule_missed", { time: dateText(t.missedMs) })}
                    <button
                      type="button"
                      className="underline"
                      onClick={() => void act(() => updateSchedule(t.id, { clearMissed: true }), "dismiss missed")}
                    >
                      {tr("dismiss")}
                    </button>
                  </p>
                )}
              </li>
            ))}
          </ul>
        )}
        {error && (
          <p role="alert" className="text-[var(--color-bad)]">
            {error}
          </p>
        )}
      </div>
    </>
  );
}

function AddTask({
  onAdd,
  onCancel,
  busy,
}: {
  onAdd: (f: {
    action: ScheduleAction;
    addr?: string;
    repeat: ScheduleRepeat;
    time?: string;
    weekdays?: number[];
    atMs?: number;
    label?: string;
  }) => void;
  onCancel: () => void;
  busy: boolean;
}) {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const [action, setAction] = useState<ScheduleAction>("save_backup");
  const [addr, setAddr] = useState(consoles[0]?.addr ?? "");
  const [repeat, setRepeat] = useState<ScheduleRepeat>("daily");
  const [time, setTime] = useState("03:00");
  const [weekdays, setWeekdays] = useState<number[]>([]);
  const [once, setOnce] = useState("");
  const [label, setLabel] = useState("");
  // A run once must be after now (the engine never runs one due before the task was added). "Now"
  // is when the form opened, then when Add was last pressed: a form left open while the picked
  // time passed must not add a task that would never run.
  const [checkedAt, setCheckedAt] = useState(() => Date.now());
  const onceAt = localInputToMs(once);
  const fields = { action, addr, repeat, time, weekdays, onceAt, label };
  const problem = formProblem(fields, checkedAt);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const now = clockNow();
    if (formProblem(fields, now)) {
      setCheckedAt(now);
      return;
    }
    onAdd({
      action,
      addr: action === "reminder" ? undefined : addr,
      repeat,
      time: repeat === "once" ? undefined : time,
      weekdays: repeat === "weekly" ? weekdays : undefined,
      atMs: repeat === "once" && onceAt ? onceAt : undefined,
      label: label.trim() || undefined,
    });
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-3 rounded-[var(--radius-field)] border border-[var(--color-border)] p-3">
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("schedule_what")}</span>
          <select className={fieldClass} value={action} onChange={(e) => setAction(e.target.value as ScheduleAction)}>
            {ACTIONS.map((a) => (
              <option key={a} value={a}>
                {tr(actionKey(a))}
              </option>
            ))}
          </select>
        </label>
        {action !== "reminder" && (
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("schedule_ps4")}</span>
            <select className={fieldClass} value={addr} onChange={(e) => setAddr(e.target.value)}>
              {consoles.length === 0 && <option value="">{tr("schedule_no_ps4")}</option>}
              {consoles.map((c) => (
                <option key={c.addr} value={c.addr}>
                  {c.name || c.addr}
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("schedule_when")}</span>
          <select className={fieldClass} value={repeat} onChange={(e) => setRepeat(e.target.value as ScheduleRepeat)}>
            <option value="daily">{tr("schedule_repeat_daily")}</option>
            <option value="weekly">{tr("schedule_repeat_weekly")}</option>
            <option value="once">{tr("schedule_repeat_once")}</option>
          </select>
        </label>
        {repeat === "once" ? (
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("schedule_at")}</span>
            <input className={fieldClass} type="datetime-local" value={once} onChange={(e) => setOnce(e.target.value)} />
          </label>
        ) : (
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("schedule_time")}</span>
            <input className={fieldClass} type="time" value={time} onChange={(e) => setTime(e.target.value)} />
          </label>
        )}
      </div>
      {repeat === "weekly" && (
        <fieldset className="flex flex-wrap gap-3">
          <legend className="mb-1 text-[var(--color-muted)]">{tr("schedule_days")}</legend>
          {WEEKDAY_KEYS.map((k, d) => (
            <label key={k} className="flex items-center gap-1">
              <input
                type="checkbox"
                checked={weekdays.includes(d)}
                onChange={(e) =>
                  setWeekdays((w) => (e.target.checked ? [...w, d].sort((a, b) => a - b) : w.filter((x) => x !== d)))
                }
              />
              {tr(k)}
            </label>
          ))}
        </fieldset>
      )}
      <label className="flex flex-col gap-1">
        <span className="text-[var(--color-muted)]">
          {tr(action === "reminder" ? "schedule_reminder_text" : "schedule_label_optional")}
        </span>
        <input className={fieldClass} value={label} onChange={(e) => setLabel(e.target.value)} maxLength={100} />
      </label>
      {action === "rest" && <p className="text-xs text-[var(--color-muted)]">{tr("schedule_rest_hint")}</p>}
      {problem && <p className="text-xs text-[var(--color-warn)]">{tr(problem)}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" onClick={onCancel}>
          <X className="h-4 w-4" aria-hidden />
          {tr("cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy || !!problem}>
          <Plus className="h-4 w-4" aria-hidden />
          {tr("schedules_add")}
        </Button>
      </div>
    </form>
  );
}

/** The time now, read when a button is pressed (never while drawing). */
const clockNow = (): number => Date.now();

