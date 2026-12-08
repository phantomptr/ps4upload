/**
 * Scheduled tasks' pure parts: when a task runs in words, and how its last run went in words.
 * lib/schedules.test.ts covers them.
 */
import type { ScheduleAction, ScheduledTask, ScheduleRun } from "../api/engine";
import { explainReason, type PlainError } from "./errorText";
import { formatBytes } from "./format";

export const ACTIONS: readonly ScheduleAction[] = ["save_backup", "cleanup_scan", "rest", "reminder"];

/** The i18n key naming an action. */
export function actionKey(a: ScheduleAction): string {
  return `schedule_action_${a}`;
}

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

/** How a run went, in words: the result of each action, or what went wrong with the engine's
 *  words as details. */
export function runWords(action: ScheduleAction, label: string, run: ScheduleRun): PlainError {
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
      return { key: "schedule_reminder", params: { label }, details: "" };
  }
}

/** A `<input type="datetime-local">` value as epoch ms on this device's clock; null if empty. */
export function localInputToMs(v: string): number | null {
  if (!v) return null;
  const t = new Date(v).getTime();
  return Number.isNaN(t) ? null : t;
}

/** What a new task still lacks, as an i18n key; null when it can be added. */
export function formProblem(f: {
  action: ScheduleAction;
  addr: string;
  repeat: "daily" | "weekly" | "once";
  time: string;
  weekdays: number[];
  onceAt: number | null;
  label: string;
}, now: number): string | null {
  if (f.action !== "reminder" && !f.addr) return "schedule_need_ps4";
  if (f.action === "reminder" && !f.label.trim()) return "schedule_need_label";
  if (f.repeat === "once") return f.onceAt && f.onceAt > now ? null : "schedule_need_future";
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(f.time)) return "schedule_need_time";
  if (f.repeat === "weekly" && f.weekdays.length === 0) return "schedule_need_days";
  return null;
}
