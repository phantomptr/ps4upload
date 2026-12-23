import { describe, expect, it } from "vitest";
import { parseScheduledTask, tzOffsetMin, type ScheduleAction } from "../api/engine";
import en from "../i18n/locales/en";
import { draftOf, formProblem, localInputToMs, runWords, stepsOf, stepWords, taskName, whenWords, type Draft } from "./schedules";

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

  it("says how a run of an older engine went", () => {
    const run = (ok: boolean, figures = {}, reason?: string) => ({ atMs: 1, ok, message: "words", figures, reason, steps: [] });
    const words = (action: ScheduleAction, label: string, r: ReturnType<typeof run>) => runWords({ action, label }, r)[0];
    expect(words("save_backup", "", run(true, { backed_up: 3 })).key).toBe("auto_backup_did");
    expect(words("save_backup", "", run(true, { backed_up: 0 })).key).toBe("auto_backup_nothing_new");
    expect(words("cleanup_scan", "", run(true, { items: 2, bytes: 2048 }))).toMatchObject({
      key: "schedule_cleanup_found",
      params: { n: 2 },
    });
    expect(words("cleanup_scan", "", run(true, { items: 0 })).key).toBe("cleanup_nothing");
    expect(words("rest", "", run(true)).key).toBe("schedule_rest_done");
    expect(words("rest", "", run(false, {}, "busy")).key).toBe("schedule_rest_busy");
    expect(words("reminder", "Back up", run(true))).toMatchObject({ key: "schedule_reminder", params: { label: "Back up" } });
    expect(words("save_backup", "", run(false, {}, "helper_not_running"))).toMatchObject({
      key: "err_helper_not_running",
    });
    expect(words("steps", "", run(false, {}, "interrupted")).key).toBe("autom_res_interrupted");
  });

  it("has words in English for every way a step ends", () => {
    const codes =
      "awake awake_already no_wake not_paired no_helper no_answer installed nothing_new left_out games_unread nothing_waiting " +
      "some_failed folder backed_up saves_wait backup scanned resting resting_already game_open friends_playing remote_play busy " +
      "left_on no_rest too_long stopped reminder";
    for (const code of codes.split(" ")) {
      const all = stepWords({ step: "x", ok: true, code, detail: "2", figures: {} });
      expect(all.length, code).toBeGreaterThan(0);
      for (const w of all) {
        expect(en[w.key as keyof typeof en], `${code}: ${w.key}`).toBeTruthy();
        expect(w.key, code).not.toBe("err_request_failed");
      }
    }
    // What an engine newer than this app says: its reason, or its own words as details.
    expect(stepWords({ step: "x", ok: false, code: "new", detail: "why", figures: {} })[0].details).toContain("why");
    const some = stepWords({ step: "install_folder", ok: true, code: "installed", detail: "1", figures: { left_out: "a.pkg" } });
    expect(some.map((w) => w.key)).toEqual(["autom_res_installed", "autom_res_left_out"]);
  });

  it("names one by what it does unless someone named it", () => {
    const t = parseScheduledTask({ id: "s", action: "rest", label: "Rest mode", repeat: "daily", time: "02:00", addr: "a" })!;
    // An engine from before the steps sends none: the action is the step.
    expect(t.steps).toEqual([{ do: "rest" }]);
    expect(taskName(t, tr)).toBe("schedule_action_rest");
    expect(taskName({ ...t, label: "Good night" }, tr)).toBe("Good night");
  });

  it("wakes first and rests last, whatever was ticked when", () => {
    const d = draftOf(null, "10.0.0.2");
    expect(stepsOf(d)).toEqual([{ do: "wake" }, { do: "back_up_saves" }, { do: "rest" }]);
    d.does = { reminder: false, rest: true, cleanup_scan: true, run_queue: true, install_folder: true, back_up_saves: true, wake: true };
    d.folder = " /games/new ";
    expect(stepsOf(d).map((s) => s.do)).toEqual(["wake", "install_folder", "run_queue", "back_up_saves", "cleanup_scan", "rest"]);
    expect(stepsOf(d)[1]).toEqual({ do: "install_folder", path: "/games/new" });
  });

  it("opens one as it was saved", () => {
    const at = new Date(2027, 0, 5, 3, 30).getTime();
    const t = parseScheduledTask({
      id: "s",
      action: "steps",
      label: "Night",
      repeat: "once",
      at_ms: at,
      addr: "10.0.0.3",
      steps: [{ do: "install_folder", path: "/x" }, { do: "rest" }, { do: "from_a_newer_engine" }],
    })!;
    const d = draftOf(t, "10.0.0.2");
    expect(d).toMatchObject({ label: "Night", addr: "10.0.0.3", repeat: "once", once: "2027-01-05T03:30", folder: "/x" });
    expect(localInputToMs(d.once)).toBe(at);
    expect(stepsOf(d)).toEqual([{ do: "install_folder", path: "/x" }, { do: "rest" }]);
  });

  it("checks one before it is saved", () => {
    const d: Draft = { ...draftOf(null, "a"), time: "02:00" };
    const does = (p: Partial<Draft["does"]>): Draft => ({ ...d, does: { ...draftOf(null, "a").does, ...p } });
    expect(formProblem(d, 0)).toBeNull();
    expect(formProblem({ ...d, addr: "" }, 0)).toBe("schedule_need_ps4");
    expect(formProblem({ ...d, time: "2:00" }, 0)).toBe("schedule_need_time");
    expect(formProblem({ ...d, repeat: "weekly" }, 0)).toBe("schedule_need_days");
    expect(formProblem(does({ install_folder: true }), 0)).toBe("autom_err_folder");
    const none = does({ wake: false, back_up_saves: false, rest: false });
    expect(formProblem(none, 0)).toBe("autom_err_steps");
    // A reminder alone needs a text, and no PS4.
    const note: Draft = { ...none, addr: "", does: { ...none.does, reminder: true } };
    expect(formProblem(note, 0)).toBe("schedule_need_label");
    expect(formProblem({ ...note, label: "Cheats" }, 0)).toBeNull();
    const once: Draft = { ...d, repeat: "once", once: "2026-12-08T03:30" };
    const at = localInputToMs(once.once)!;
    expect(formProblem(once, at + 1)).toBe("schedule_need_future");
    expect(formProblem(once, at - 1)).toBeNull();
    // Its own date, over by now, is no reason not to rename it.
    expect(formProblem({ ...once, label: "x" }, at + 1, once)).toBeNull();
  });

  it("reads a date and time picked on this device", () => {
    expect(localInputToMs("")).toBeNull();
    expect(localInputToMs("2026-12-08T03:30")).toBe(new Date(2026, 11, 8, 3, 30).getTime());
  });
});
