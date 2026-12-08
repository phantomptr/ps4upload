import { describe, expect, it } from "vitest";
import { parseScheduledTask, tzOffsetMin } from "../api/engine";
import { formProblem, localInputToMs, runWords, whenWords } from "./schedules";

const tr = (k: string, v?: Record<string, string | number>) => (v ? `${k} ${JSON.stringify(v)}` : k);

describe("scheduled tasks", () => {
  it("reads the engine's task and leaves out what it does not know", () => {
    const t = parseScheduledTask({
      id: "s1",
      label: "Nightly",
      action: "save_backup",
      addr: "192.0.2.10",
      repeat: "weekly",
      time: "03:30",
      weekdays: [1, 4],
      enabled: true,
      next_ms: 5,
      last: { at_ms: 4, ok: true, message: "x", figures: { backed_up: 2 } },
    });
    expect(t).toMatchObject({ id: "s1", repeat: "weekly", weekdays: [1, 4], nextMs: 5, last: { ok: true } });
    expect(parseScheduledTask({ id: "s2", action: "shutdown", repeat: "daily" })).toBeNull();
    expect(typeof tzOffsetMin()).toBe("number");
    expect(tzOffsetMin(new Date())).toBe(-new Date().getTimezoneOffset());
  });

  it("says when a task runs", () => {
    const base = parseScheduledTask({ id: "s", action: "rest", repeat: "daily", time: "02:00", addr: "a" })!;
    expect(whenWords(base, tr, () => "")).toBe('schedule_daily_at {"time":"02:00"}');
    expect(whenWords({ ...base, repeat: "weekly", weekdays: [0, 6] }, tr, () => "")).toBe(
      'schedule_weekly_at {"days":"weekday_sun, weekday_sat","time":"02:00"}',
    );
    expect(whenWords({ ...base, repeat: "once", atMs: 9 }, tr, () => "then")).toBe('schedule_once_at {"time":"then"}');
  });

  it("says how a run went", () => {
    const run = (ok: boolean, figures = {}, reason?: string) => ({ atMs: 1, ok, message: "words", figures, reason });
    expect(runWords("save_backup", "", run(true, { backed_up: 3 })).key).toBe("auto_backup_did");
    expect(runWords("save_backup", "", run(true, { backed_up: 0 })).key).toBe("auto_backup_nothing_new");
    expect(runWords("cleanup_scan", "", run(true, { items: 2, bytes: 2048 }))).toMatchObject({
      key: "schedule_cleanup_found",
      params: { n: 2 },
    });
    expect(runWords("cleanup_scan", "", run(true, { items: 0 })).key).toBe("cleanup_nothing");
    expect(runWords("rest", "", run(true)).key).toBe("schedule_rest_done");
    expect(runWords("rest", "", run(false, {}, "busy")).key).toBe("schedule_rest_busy");
    expect(runWords("reminder", "Back up", run(true))).toMatchObject({ key: "schedule_reminder", params: { label: "Back up" } });
    expect(runWords("save_backup", "", run(false, {}, "helper_not_running"))).toMatchObject({
      key: "err_helper_not_running",
    });
  });

  it("checks a new task before it is added", () => {
    const f = { action: "rest" as const, addr: "a", repeat: "daily" as const, time: "02:00", weekdays: [], onceAt: null, label: "" };
    expect(formProblem(f, 0)).toBeNull();
    expect(formProblem({ ...f, addr: "" }, 0)).toBe("schedule_need_ps4");
    expect(formProblem({ ...f, time: "2:00" }, 0)).toBe("schedule_need_time");
    expect(formProblem({ ...f, repeat: "weekly" }, 0)).toBe("schedule_need_days");
    expect(formProblem({ ...f, repeat: "once", onceAt: 5 }, 10)).toBe("schedule_need_future");
    expect(formProblem({ ...f, repeat: "once", onceAt: 15 }, 10)).toBeNull();
    expect(formProblem({ ...f, action: "reminder", addr: "" }, 0)).toBe("schedule_need_label");
    expect(localInputToMs("")).toBeNull();
    expect(localInputToMs("2026-12-08T03:30")).toBe(new Date("2026-12-08T03:30").getTime());
  });
});
