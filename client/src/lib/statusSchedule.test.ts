import { describe, expect, it } from "vitest";
import { applyCheck, nextCheckDelay, DOWN_SLOW_POLL_MS, STATUS_POLL_MS, WAKE_POLL_MS } from "./statusSchedule";
import type { ConsoleRuntime } from "../state/consoleStatus";

const up: ConsoleRuntime = { light: "up", status: { helperUp: true }, at: 1 };
const unknown: ConsoleRuntime = { light: "unknown" };
const idle = { status: { helperUp: false }, light: "idle" as const };

describe("what one check means", () => {
  it("keeps a PS4 that was up through two misses, and believes the third", () => {
    let m = 0;
    let rt = up;
    for (const answer of ["unreachable", idle] as const) {
      const r = applyCheck(rt, m, answer, 5);
      expect(r.runtime).toBe(up);
      m = r.misses;
      rt = r.runtime;
    }
    expect(applyCheck(rt, m, "unreachable", 5).runtime.light).toBe("down");
    expect(applyCheck(rt, m, idle, 5).runtime.light).toBe("idle");
  });

  it("starts counting again after an answer", () => {
    expect(applyCheck(up, 2, { status: { helperUp: true }, light: "up" }, 9)).toMatchObject({ misses: 0, outcome: "up" });
  });

  it("confirms a PS4 not seen yet before calling it down, but believes one that says its helper is off", () => {
    expect(applyCheck(unknown, 0, "unreachable", 5).runtime.light).toBe("unknown");
    expect(applyCheck(unknown, 2, "unreachable", 5).runtime.light).toBe("down");
    expect(applyCheck(unknown, 0, idle, 5).runtime.light).toBe("idle");
  });

  it("a helper that wants pairing is there, never down", () => {
    const r = applyCheck(up, 2, { status: { helperUp: true, paired: false }, light: "pairing" }, 5);
    expect(r).toMatchObject({ misses: 0, outcome: "up", runtime: { light: "pairing" } });
    expect(applyCheck(r.runtime, 0, "unreachable", 6).runtime.light).toBe("pairing");
  });

  it("an engine that does not answer says nothing about the PS4", () => {
    expect(applyCheck(up, 2, "blind", 5)).toEqual({ runtime: up, misses: 2, outcome: "blind" });
  });
});

describe("when it is asked again", () => {
  const base = { now: 1000, streak: 0, selected: true };
  it("settled: every 10 seconds; a miss: within seconds", () => {
    expect(nextCheckDelay({ ...base, outcome: "up", light: "up" })).toBe(STATUS_POLL_MS);
    expect(nextCheckDelay({ ...base, outcome: "miss", light: "up", streak: 1 })).toBe(3000);
    expect(nextCheckDelay({ ...base, outcome: "miss", light: "up", streak: 2 })).toBe(5000);
    expect(nextCheckDelay({ ...base, outcome: "miss", light: "unknown", streak: 1 })).toBe(1000);
  });
  it("asks one that stays off and is not on show less often", () => {
    expect(nextCheckDelay({ ...base, outcome: "miss", light: "down", streak: 9, selected: false })).toBe(DOWN_SLOW_POLL_MS);
    expect(nextCheckDelay({ ...base, outcome: "miss", light: "down", streak: 9 })).toBe(STATUS_POLL_MS);
  });
  it("asks often after a wake, until it answers", () => {
    expect(nextCheckDelay({ ...base, outcome: "miss", light: "down", streak: 9, wakeUntil: 2000 })).toBe(WAKE_POLL_MS);
    expect(nextCheckDelay({ ...base, outcome: "up", light: "up", wakeUntil: 2000 })).toBe(STATUS_POLL_MS);
  });
  it("backs off while the engine is gone, and asks fast while it starts", () => {
    expect(nextCheckDelay({ ...base, outcome: "blind", light: "up", streak: 1, engineStarting: true })).toBe(1000);
    expect(nextCheckDelay({ ...base, outcome: "blind", light: "up", streak: 9 })).toBe(STATUS_POLL_MS);
  });
});
