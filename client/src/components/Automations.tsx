import { useCallback, useEffect, useState, type FormEvent } from "react";
import { CalendarClock, FolderOpen, Loader2, Pencil, Play, Plus, Square, Trash2, X } from "lucide-react";
import {
  addSchedule,
  EngineError,
  listSchedules,
  removeSchedule,
  runSchedule,
  stopSchedule,
  timeZone,
  updateSchedule,
  type ScheduledTask,
  type ScheduleFields,
  type ScheduleRepeat,
  type ScheduleStep,
} from "../api/engine";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";
import { useFolderPick } from "./FolderPick";
import { errorText, plainText } from "../lib/errorText";
import { logAction } from "../lib/appLog";
import {
  draftOf,
  formProblem,
  givenName,
  leftOn,
  localInputToMs,
  needsPs4,
  runWords,
  STEP_KEY,
  stepsOf,
  stepsText,
  stepWords,
  taskName,
  WEEKDAY_KEYS,
  whenWords,
  type Draft,
} from "../lib/schedules";
import { useConsolesStore } from "../state/consoles";
import { useLangStore, useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const POLL_MS = 5_000;
const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** Settings › Automations: what the engine does by itself at a time of day, with no window open
 *  (its schedules.rs): wake a PS4, install new packages from a folder, back up its saves, rest
 *  mode, or only a reminder. */
export function Automations() {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const lang = useLangStore((s) => s.lang);
  const consoles = useConsolesStore((s) => s.consoles);
  const [tasks, setTasks] = useState<ScheduledTask[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** The id of the one being changed, "new", or none. */
  const [editing, setEditing] = useState<string | null>(null);

  const dateText = useCallback((ms: number) => formatDate(ms, "datetime", lang), [lang]);

  const load = useCallback(async () => {
    try {
      setTasks(await listSchedules({ quiet: true }));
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
    setError(null);
    try {
      await job();
      logAction(`schedules: ${what}`);
      await load();
    } catch (e) {
      const taken = what === "run" && e instanceof EngineError && e.reason === "busy";
      setError(taken ? tr("autom_err_busy") : errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const ps4Name = (addr?: string) => (addr ? consoles.find((c) => c.addr === addr)?.name || addr : "");

  return (
    <>
      {dialog}
      <div className="flex flex-col gap-3 text-sm" data-testid="automations">
        <p className="text-xs text-[var(--color-muted)]">{tr("schedules_hint")}</p>
        {tasks === null && !error && (
          <p className="flex items-center gap-2 text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
        {tasks && tasks.length > 0 && (
          <ul className="flex flex-col gap-2">
            {tasks.map((t) =>
              editing === t.id ? (
                <li key={t.id}>
                  <AutomationForm
                    task={t}
                    busy={busy}
                    onCancel={() => setEditing(null)}
                    onSave={(f) =>
                      void act(async () => {
                        await updateSchedule(t.id, f);
                        setEditing(null);
                      }, "change")
                    }
                  />
                </li>
              ) : (
                <li
                  key={t.id}
                  data-testid="automation"
                  className="flex flex-col gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2"
                >
                  <div className="flex items-start gap-3">
                    <CalendarClock className="mt-0.5 h-4 w-4 shrink-0" aria-hidden />
                    <div className="min-w-0 flex-1">
                      <p className="break-words font-medium" dir="auto">
                        {taskName(t, tr)}
                      </p>
                      <p className="text-xs text-[var(--color-muted)]">
                        {[
                          whenWords(t, tr, dateText),
                          ps4Name(t.addr),
                          t.enabled && t.nextMs ? tr("schedule_next", { time: dateText(t.nextMs) }) : "",
                          t.enabled ? "" : tr("schedule_off"),
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </p>
                      {givenName(t) && <p className="text-xs text-[var(--color-muted)]">{stepsText(t.steps, tr)}</p>}
                    </div>
                    <input
                      type="checkbox"
                      className="switch shrink-0"
                      aria-label={taskName(t, tr)}
                      checked={t.enabled}
                      disabled={busy}
                      onChange={(e) => void act(() => updateSchedule(t.id, { enabled: e.target.checked }), "switch")}
                    />
                  </div>
                  {t.running ? (
                    <p role="status" className="flex items-center gap-2 text-xs text-[var(--color-accent-bright)]">
                      <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                      {tr("autom_running")}
                    </p>
                  ) : (
                    t.last && <LastRun task={t} time={dateText(t.last.atMs)} />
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
                  <div className="flex flex-wrap gap-1">
                    {t.running ? (
                      <Button size="sm" disabled={busy} onClick={() => void act(() => stopSchedule(t.id), "stop")}>
                        <Square className="h-4 w-4" aria-hidden />
                        {tr("autom_stop")}
                      </Button>
                    ) : (
                      <Button size="sm" variant="ghost" disabled={busy} onClick={() => void act(() => runSchedule(t.id), "run")}>
                        <Play className="h-4 w-4" aria-hidden />
                        {tr("schedule_run_now")}
                      </Button>
                    )}
                    <Button size="sm" variant="ghost" disabled={busy || t.running} onClick={() => setEditing(t.id)}>
                      <Pencil className="h-4 w-4" aria-hidden />
                      {tr("autom_change")}
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={busy}
                      onClick={() =>
                        void confirm({
                          title: tr("schedule_remove_title", { name: taskName(t, tr) }),
                          body: tr("schedule_remove_body"),
                          danger: true,
                          confirmLabel: tr("schedule_remove_yes"),
                        }).then((yes) => {
                          if (yes) void act(() => removeSchedule(t.id), "remove");
                        })
                      }
                      aria-label={tr("schedule_remove_name", { name: taskName(t, tr) })}
                    >
                      <Trash2 className="h-4 w-4" aria-hidden />
                    </Button>
                  </div>
                </li>
              ),
            )}
          </ul>
        )}
        {editing === "new" ? (
          <AutomationForm
            task={null}
            busy={busy}
            onCancel={() => setEditing(null)}
            onSave={(f) =>
              void act(async () => {
                await addSchedule(f);
                setEditing(null);
              }, `add ${f.steps?.map((s) => s.do).join(" ")}`)
            }
          />
        ) : (
          tasks && (
            <div>
              <Button size="sm" variant="primary" onClick={() => setEditing("new")}>
                <Plus className="h-4 w-4" aria-hidden />
                {tr("schedules_add")}
              </Button>
            </div>
          )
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

/** How the last run went: a line for each step. */
function LastRun({ task, time }: { task: ScheduledTask; time: string }) {
  const tr = useTr();
  const run = task.last;
  if (!run) return null;
  const lines = run.steps.length
    ? run.steps.flatMap((s) =>
        stepWords(s, task.label).map((w) => ({
          text: plainText(tr, w),
          tone: s.ok ? "" : leftOn(s) ? "text-[var(--color-warn)]" : "text-[var(--color-bad)]",
        })),
      )
    : runWords(task, run).map((w) => ({ text: plainText(tr, w), tone: run.ok ? "" : "text-[var(--color-bad)]" }));
  return (
    <div className="text-xs" data-testid="last-run">
      <p className="text-[var(--color-muted)]">{tr("schedule_last", { time })}</p>
      <ul className="mt-0.5 flex flex-col gap-0.5">
        {lines.map((l, i) => (
          <li key={i} className={`break-words ${l.tone}`}>
            {l.text}
          </li>
        ))}
      </ul>
    </div>
  );
}

function AutomationForm({
  task,
  busy,
  onSave,
  onCancel,
}: {
  task: ScheduledTask | null;
  busy: boolean;
  onSave: (f: ScheduleFields) => void;
  onCancel: () => void;
}) {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const picker = useFolderPick();
  const [was] = useState(() => draftOf(task, consoles[0]?.addr ?? ""));
  const [d, setD] = useState<Draft>(was);
  // The zone it was made in stays, also when it is changed from somewhere else.
  const [zone] = useState(() => task?.tz ?? timeZone());
  // A run once must be after now (the engine never runs one due before the task was added). "Now"
  // is when the form opened, then when Save was last pressed: a form left open while the picked
  // time passed must not add a task that would never run.
  const [checkedAt, setCheckedAt] = useState(() => Date.now());
  const problem = formProblem(d, checkedAt, task ? was : null);
  const set = (p: Partial<Draft>) => setD((cur) => ({ ...cur, ...p }));
  const once = d.repeat === "once";

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const now = clockNow();
    if (formProblem(d, now, task ? was : null)) {
      setCheckedAt(now);
      return;
    }
    const steps = stepsOf(d);
    onSave({
      // Someone's own order (the API takes any) stays unless what it does was changed here.
      steps: task && JSON.stringify(steps) === JSON.stringify(stepsOf(was)) ? undefined : steps,
      addr: needsPs4(d) ? d.addr : undefined,
      repeat: d.repeat,
      time: once ? undefined : d.time,
      tz: once ? undefined : zone,
      weekdays: d.repeat === "weekly" ? d.weekdays : undefined,
      // (The field has no seconds: the same date sent again would be another moment.)
      atMs: once && !(task?.repeat === "once" && d.once === was.once) ? (localInputToMs(d.once) ?? undefined) : undefined,
      label: d.label.trim(),
    });
  };

  const step = (what: ScheduleStep["do"], hint?: string) => (
    <div>
      <label className="flex min-h-9 items-center gap-2">
        <input type="checkbox" className="shrink-0" checked={d.does[what]} onChange={(e) => set({ does: { ...d.does, [what]: e.target.checked } })} />
        {tr(STEP_KEY[what])}
      </label>
      {d.does[what] && hint && <p className="ps-6 text-xs text-[var(--color-muted)]">{hint}</p>}
    </div>
  );

  return (
    <form
      onSubmit={submit}
      data-testid="automation-form"
      className="flex flex-col gap-3 rounded-[var(--radius-field)] border border-[var(--color-border)] p-3"
    >
      {picker.dialog}
      <label className="flex flex-col gap-1">
        <span className="text-[var(--color-muted)]">{tr(d.does.reminder ? "schedule_reminder_text" : "schedule_label_optional")}</span>
        <input className={fieldClass} value={d.label} onChange={(e) => set({ label: e.target.value })} maxLength={100} />
      </label>
      <div className="flex flex-wrap items-end gap-3">
        {needsPs4(d) && (
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("schedule_ps4")}</span>
            <select className={fieldClass} value={d.addr} onChange={(e) => set({ addr: e.target.value })}>
              {consoles.length === 0 && <option value="">{tr("schedule_no_ps4")}</option>}
              {/* One that is no longer in the list keeps its address. */}
              {d.addr && !consoles.some((c) => c.addr === d.addr) && <option value={d.addr}>{d.addr}</option>}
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
          <select className={fieldClass} value={d.repeat} onChange={(e) => set({ repeat: e.target.value as ScheduleRepeat })}>
            <option value="daily">{tr("schedule_repeat_daily")}</option>
            <option value="weekly">{tr("schedule_repeat_weekly")}</option>
            <option value="once">{tr("schedule_repeat_once")}</option>
          </select>
        </label>
        {once ? (
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("schedule_at")}</span>
            <input className={fieldClass} type="datetime-local" value={d.once} onChange={(e) => set({ once: e.target.value })} />
          </label>
        ) : (
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">
              {tr("schedule_time")}
              {zone && zone !== timeZone() ? ` (${zone})` : ""}
            </span>
            <input className={fieldClass} type="time" value={d.time} onChange={(e) => set({ time: e.target.value })} />
          </label>
        )}
      </div>
      {d.repeat === "weekly" && (
        <fieldset>
          <legend className="mb-1 text-[var(--color-muted)]">{tr("schedule_days")}</legend>
          <div className="flex flex-wrap gap-x-3">
            {WEEKDAY_KEYS.map((k, day) => (
              <label key={k} className="flex min-h-9 items-center gap-1">
                <input
                  type="checkbox"
                  checked={d.weekdays.includes(day)}
                  onChange={(e) =>
                    set({ weekdays: e.target.checked ? [...d.weekdays, day].sort((a, b) => a - b) : d.weekdays.filter((x) => x !== day) })
                  }
                />
                {tr(k)}
              </label>
            ))}
          </div>
        </fieldset>
      )}
      <fieldset>
        <legend className="mb-1 text-[var(--color-muted)]">{tr("autom_steps")}</legend>
        {step("wake", tr("autom_wake_hint"))}
        {step("install_folder")}
        {d.does.install_folder && (
          <div className="flex flex-col gap-1 pb-1 ps-6">
            <label className="flex flex-col gap-1">
              <span className="text-xs text-[var(--color-muted)]">{tr("autom_folder")}</span>
              <input
                className={`${fieldClass} w-full min-w-0`}
                value={d.folder}
                onChange={(e) => set({ folder: e.target.value })}
                autoComplete="off"
                spellCheck={false}
                dir="ltr"
              />
            </label>
            <div>
              <Button
                size="sm"
                type="button"
                onClick={() =>
                  void picker.pickHere(tr("autom_folder")).then((folder) => {
                    if (folder) set({ folder });
                  })
                }
              >
                <FolderOpen className="h-4 w-4" aria-hidden />
                {tr("auto_backup_choose")}
              </Button>
            </div>
            <p className="text-xs text-[var(--color-muted)]">{tr("autom_folder_hint")}</p>
          </div>
        )}
        {step("run_queue")}
        {step("back_up_saves", tr("autom_backup_hint", { place: `${tr("nav_saves")} › ${tr("auto_backup_title")}` }))}
        {step("cleanup_scan")}
        {step("rest", tr("schedule_rest_hint"))}
        {step("reminder")}
      </fieldset>
      {problem && <p className="text-xs text-[var(--color-warn)]">{tr(problem)}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" onClick={onCancel}>
          <X className="h-4 w-4" aria-hidden />
          {tr("cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy || !!problem}>
          {tr("save")}
        </Button>
      </div>
    </form>
  );
}

/** The time now, read when a button is pressed (never while drawing). */
const clockNow = (): number => Date.now();
