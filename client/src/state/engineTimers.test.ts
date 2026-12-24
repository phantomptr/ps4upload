import { beforeEach, describe, expect, it } from "vitest";
import { parseAutoBackup, parseScheduledTask } from "../api/engine";
import { useActivity } from "./activity";
import { notePasses, noteRuns } from "./engineTimers";

const pass = (at: number, backedUp: number, error?: string, waiting: { title_id: string; why: string }[] = []) =>
  parseAutoBackup({
    settings: { enabled: true, consoles: ["192.0.2.10"] },
    consoles: [
      {
        addr: "192.0.2.10",
        last: {
          at_ms: at,
          backed_up: Array.from({ length: backedUp }, (_, i) => ({ title_id: `CUSA0000${i}`, folder: "/x" })),
          unchanged: 0,
          waiting,
          error,
          reason: error ? "helper_not_running" : undefined,
        },
      },
    ],
  });

describe("automatic backups in Activity", () => {
  beforeEach(() => useActivity.setState({ entries: [] }));

  it("the first look only learns; later passes that did something become entries", () => {
    let seen = notePasses(pass(10, 2), {}, true);
    expect(seen).toEqual({ "192.0.2.10": 10 });
    expect(useActivity.getState().entries).toHaveLength(0);
    // The same pass again: nothing new.
    seen = notePasses(pass(10, 2), seen, false);
    expect(useActivity.getState().entries).toHaveLength(0);
    // A pass that changed nothing: no entry.
    seen = notePasses(pass(20, 0), seen, false);
    expect(useActivity.getState().entries).toHaveLength(0);
    seen = notePasses(pass(30, 1), seen, false);
    let [e] = useActivity.getState().entries;
    expect(e).toMatchObject({ kind: "save_backup", outcome: "done", addr: "192.0.2.10" });
    seen = notePasses(pass(40, 0, "down"), seen, false);
    [e] = useActivity.getState().entries;
    expect(e.outcome).toBe("failed");
    expect(seen["192.0.2.10"]).toBe(40);
  });

  it("a game that can't be backed up is a failed entry, once until it changes", () => {
    const outcomes = () => useActivity.getState().entries.map((e) => e.outcome);
    const full = [{ title_id: "CUSA00001", why: "no_space" }];
    let seen = notePasses(pass(10, 0), {}, true);
    seen = notePasses(pass(20, 0, undefined, [{ title_id: "CUSA00001", why: "game_open" }]), seen, false);
    expect(outcomes()).toEqual([]);
    seen = notePasses(pass(30, 0, undefined, full), seen, false);
    expect(outcomes()).toEqual(["failed"]);
    seen = notePasses(pass(40, 0, undefined, full), seen, false);
    expect(outcomes()).toEqual(["failed"]);
    // It went well in between: the next failure is news again.
    seen = notePasses(pass(50, 0), seen, false);
    notePasses(pass(60, 0, undefined, full), seen, false);
    expect(outcomes()).toEqual(["failed", "failed"]);
  });
});

describe("scheduled tasks in Activity", () => {
  beforeEach(() => useActivity.setState({ entries: [] }));

  it("each new run is an entry; a reminder names itself", () => {
    const task = (at: number, ok = true) =>
      parseScheduledTask({
        id: "s1",
        label: "Back up the cheats",
        action: "reminder",
        repeat: "daily",
        time: "20:00",
        enabled: true,
        last: { at_ms: at, ok, message: "Back up the cheats" },
      })!;
    let seen = noteRuns([task(10)], {}, true);
    expect(useActivity.getState().entries).toHaveLength(0);
    seen = noteRuns([task(10)], seen, false);
    expect(useActivity.getState().entries).toHaveLength(0);
    seen = noteRuns([task(20)], seen, false);
    const [e] = useActivity.getState().entries;
    expect(e).toMatchObject({ kind: "schedule", label: "Back up the cheats", outcome: "done" });
    expect(seen).toEqual({ s1: 20 });
  });

  it("an automation's run says each step in the app's words", () => {
    const night = parseScheduledTask({
      id: "s2",
      label: "Automation",
      action: "steps",
      steps: [{ do: "wake" }, { do: "rest" }],
      repeat: "daily",
      time: "02:00",
      enabled: true,
      last: {
        at_ms: 5,
        ok: false,
        message: "x",
        steps: [
          { step: "wake", ok: true, code: "awake" },
          { step: "rest", ok: false, code: "game_open", detail: "CUSA00001" },
        ],
      },
    })!;
    noteRuns([night], {}, false);
    const [e] = useActivity.getState().entries;
    expect(e).toMatchObject({ label: "Wake the PS4, Rest mode", outcome: "failed" });
    expect(e.error).toBe("The PS4 woke up\nLeft on: a game is open");
  });
});
