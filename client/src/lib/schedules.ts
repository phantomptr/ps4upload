/**
 * Automations' pure parts (the engine's schedules.rs and automations.rs): when one runs in words,
 * how its last run went in words, and the form's fields. lib/schedules.test.ts covers them.
 */
import type { ScheduleAction, ScheduledTask, ScheduleRepeat, ScheduleRun, ScheduleStep, ScheduleStepResult } from "../api/engine";
import { explainReason, type PlainError } from "./errorText";
import { formatBytes } from "./format";

/** The i18n key naming each step. */
export const STEP_KEY: Readonly<Record<ScheduleStep["do"], string>> = {
  wake: "autom_step_wake",
  install_folder: "autom_step_install",
  run_queue: "autom_step_queue",
  back_up_saves: "schedule_action_save_backup",
  cleanup_scan: "schedule_action_cleanup_scan",
  rest: "schedule_action_rest",
  reminder: "schedule_action_reminder",
};

/** The i18n keys of the week's days, Sunday first (0). */
export const WEEKDAY_KEYS: readonly string[] = [
  "weekday_sun",
  "weekday_mon",
  "weekday_tue",
  "weekday_wed",
  "weekday_thu",
  "weekday_fri",
  "weekday_sat",
];

type Tr = (key: string, vars?: Record<string, string | number>) => string;

/** The names the engine gives a task nobody named, in English. */
const UNNAMED: readonly string[] = ["", "Save backup", "Look for leftovers", "Rest mode", "Reminder", "Automation"];

/** The name someone gave it; "" when nobody did. */
export function givenName(t: Pick<ScheduledTask, "label">): string {
  return UNNAMED.includes(t.label) ? "" : t.label;
}

/** What it does, in words. */
export function stepsText(steps: readonly ScheduleStep[], tr: Tr): string {
  return steps.map((s) => tr(STEP_KEY[s.do])).join(", ");
}

/** Its name, else what it does. */
export function taskName(t: Pick<ScheduledTask, "label" | "steps">, tr: Tr): string {
  return givenName(t) || stepsText(t.steps, tr) || t.label;
}

/** When a task runs, in words: "Every day at 03:30", "Mon, Thu at 03:30", "Once, <date>". */
export function whenWords(t: ScheduledTask, tr: Tr, dateText: (ms: number) => string): string {
  switch (t.repeat) {
    case "daily":
      return tr("schedule_daily_at", { time: t.time ?? "" });
    case "weekly":
      return tr("schedule_weekly_at", {
        days: t.weekdays.map((d) => tr(WEEKDAY_KEYS[d] ?? "")).join(", "),
        time: t.time ?? "",
      });
    case "once":
      return tr("schedule_once_at", { time: t.atMs ? dateText(t.atMs) : "" });
  }
}

/** The steps' ends that need nothing but their own words. */
const RESULT_KEY: Readonly<Record<string, string>> = {
  awake: "autom_res_awake",
  awake_already: "autom_res_awake_already",
  no_wake: "autom_res_no_wake",
  not_paired: "autom_res_not_paired",
  no_helper: "err_helper_not_running",
  no_answer: "err_console_unreachable",
  nothing_new: "autom_res_nothing_new",
  games_unread: "autom_res_games_unread",
  nothing_waiting: "autom_res_nothing_waiting",
  resting: "schedule_rest_done",
  resting_already: "autom_res_resting_already",
  game_open: "autom_res_game_open",
  friends_playing: "autom_res_friends_playing",
  remote_play: "autom_res_remote_play",
  busy: "autom_res_busy",
  left_on: "autom_res_left_on",
  no_rest: "autom_res_no_rest",
  too_long: "autom_res_too_long",
  stopped: "autom_res_stopped",
};

/** Ends whose detail helps a person who looks into it. The others' is a name or a repeat. */
const WITH_DETAILS: readonly string[] = ["no_wake", "no_answer", "games_unread", "left_on", "no_rest"];

/** The PS4 was left on because someone, or something, uses it: nothing went wrong. */
export function leftOn(r: ScheduleStepResult): boolean {
  return ["game_open", "friends_playing", "remote_play", "busy", "left_on"].includes(r.code);
}

/** How one step went, in words. */
export function stepWords(r: ScheduleStepResult, label = ""): PlainError[] {
  const n = (k: string) => (typeof r.figures[k] === "number" ? r.figures[k] : 0);
  const say = (key: string, params?: PlainError["params"]): PlainError => ({ key, params, details: "" });
  const key = RESULT_KEY[r.code];
  if (key) return [{ key, details: WITH_DETAILS.includes(r.code) ? r.detail : "" }];
  switch (r.code) {
    case "installed": {
      const left = r.figures.left_out;
      return [say("autom_res_installed", { count: r.detail }), ...(typeof left === "string" ? [say("autom_res_left_out", { names: left })] : [])];
    }
    case "left_out":
      return [say("autom_res_left_out", { names: r.detail })];
    case "some_failed":
    case "folder":
    case "backup":
      return [say(`autom_res_${r.code}`, { detail: r.detail })];
    case "backed_up":
    case "saves_wait":
      return [
        ...(n("backed_up") > 0 ? [say("auto_backup_did", { n: n("backed_up") })] : []),
        ...(n("waiting") > 0 ? [say("auto_backup_waiting_game", { n: n("waiting") })] : []),
        ...(n("backed_up") + n("waiting") === 0 ? [say("auto_backup_nothing_new")] : []),
      ];
    case "scanned":
      return [n("items") > 0 ? say("schedule_cleanup_found", { n: n("items"), size: formatBytes(n("bytes")) }) : say("cleanup_nothing")];
    case "reminder":
      return [say("schedule_reminder", { label: r.detail || label })];
    default:
      return [explainReason(r.reason, r.detail)];
  }
}

/** How a run went, in words: a line or two for each step. */
export function runWords(t: Pick<ScheduledTask, "action" | "label">, run: ScheduleRun): PlainError[] {
  if (run.steps.length > 0) return run.steps.flatMap((s) => stepWords(s, t.label));
  if (run.reason === "interrupted") return [{ key: "autom_res_interrupted", details: "" }];
  return [oldRunWords(t.action, t.label, run)];
}

/** A run that says no steps: an engine from before them did it. */
function oldRunWords(action: ScheduleAction, label: string, run: ScheduleRun): PlainError {
  if (!run.ok) {
    if (action === "rest" && run.reason === "busy") return { key: "schedule_rest_busy", details: "" };
    const p = explainReason(run.reason, run.message);
    return { ...p, details: p.details || run.message };
  }
  const n = (k: string) => (typeof run.figures[k] === "number" ? (run.figures[k] as number) : 0);
  switch (action) {
    case "save_backup":
      return n("backed_up") > 0
        ? { key: "auto_backup_did", params: { n: n("backed_up") }, details: "" }
        : { key: "auto_backup_nothing_new", details: "" };
    case "cleanup_scan":
      return n("items") > 0
        ? { key: "schedule_cleanup_found", params: { n: n("items"), size: formatBytes(n("bytes")) }, details: "" }
        : { key: "cleanup_nothing", details: "" };
    case "rest":
      return { key: "schedule_rest_done", details: "" };
    case "reminder":
    case "steps":
      return { key: "schedule_reminder", params: { label }, details: "" };
  }
}

/** A `<input type="datetime-local">` value as epoch ms on this device's clock; null if empty. */
export function localInputToMs(v: string): number | null {
  if (!v) return null;
  const t = new Date(v).getTime();
  return Number.isNaN(t) ? null : t;
}

/** Epoch ms as a `<input type="datetime-local">` value on this device's clock. */
export function msToLocalInput(ms: number): string {
  const d = new Date(ms);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** The form's fields. */
export interface Draft {
  label: string;
  addr: string;
  repeat: ScheduleRepeat;
  time: string;
  weekdays: number[];
  /** A `<input type="datetime-local">` value. */
  once: string;
  does: Record<ScheduleStep["do"], boolean>;
  folder: string;
}

/** The order steps make sense in: awake first, rest mode last. */
const ORDER: readonly ScheduleStep["do"][] = ["wake", "install_folder", "run_queue", "back_up_saves", "cleanup_scan", "rest", "reminder"];

/** The form for `t`, or for a new one on the PS4 `addr`. */
export function draftOf(t: ScheduledTask | null, addr: string): Draft {
  const has = (what: ScheduleStep["do"], fresh = false) => (t ? t.steps.some((s) => s.do === what) : fresh);
  const folder = t?.steps.find((s) => s.do === "install_folder");
  return {
    label: t ? givenName(t) : "",
    addr: t?.addr ?? addr,
    repeat: t?.repeat ?? "daily",
    time: t?.time ?? "02:00",
    weekdays: t?.weekdays ?? [],
    once: t?.atMs ? msToLocalInput(t.atMs) : "",
    does: {
      wake: has("wake", true),
      install_folder: has("install_folder"),
      run_queue: has("run_queue"),
      back_up_saves: has("back_up_saves", true),
      cleanup_scan: has("cleanup_scan"),
      rest: has("rest", true),
      reminder: has("reminder"),
    },
    folder: folder && "path" in folder ? folder.path : "",
  };
}

export function stepsOf(d: Draft): ScheduleStep[] {
  return ORDER.filter((s) => d.does[s]).map((s): ScheduleStep => (s === "install_folder" ? { do: s, path: d.folder.trim() } : { do: s }));
}

/** Whether it does something to a PS4 (a reminder alone does not). */
export function needsPs4(d: Draft): boolean {
  return ORDER.some((s) => s !== "reminder" && d.does[s]);
}

/** What an automation still lacks, as an i18n key; null when it can be saved. `was`: the one being
 *  changed; its own date may be over. */
export function formProblem(d: Draft, now: number, was: Draft | null = null): string | null {
  if (stepsOf(d).length === 0) return "autom_err_steps";
  if (needsPs4(d) && !d.addr) return "schedule_need_ps4";
  if (d.does.install_folder && !d.folder.trim()) return "autom_err_folder";
  if (d.does.reminder && !d.label.trim()) return "schedule_need_label";
  if (d.repeat === "once") {
    const at = localInputToMs(d.once);
    if (was?.repeat === "once" && was.once === d.once) return null;
    return at && at > now ? null : "schedule_need_future";
  }
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(d.time)) return "schedule_need_time";
  if (d.repeat === "weekly" && d.weekdays.length === 0) return "schedule_need_days";
  return null;
}
