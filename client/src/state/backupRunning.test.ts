import { beforeEach, describe, expect, it, vi } from "vitest";

const cancel = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock("../api/engine", async (real) => ({ ...(await real<object>()), cancelBackupRuns: cancel }));

import type { BackupRunSummary } from "../api/engine";
import { loadEntries } from "../lib/activity";
import { stopActivity, useActivity } from "./activity";
import { noteBackupRun } from "./backupRunning";

const run = (id: string, state: string, done: number) => ({
  host: "192.0.2.10",
  summary: { id, state, bytes_done: done, bytes_total: 100 } as unknown as BackupRunSummary,
});
const entries = () => useActivity.getState().entries;

describe("a running automatic backup among the running jobs", () => {
  beforeEach(() => {
    useActivity.setState({ entries: [], stoppable: {} });
    cancel.mockClear();
  });

  it("shows how far it is, once, and goes when it ends", () => {
    expect(noteBackupRun(null)).toBe(false);
    expect(noteBackupRun(run("a", "done", 100))).toBe(false);
    expect(entries()).toEqual([]);
    expect(noteBackupRun(run("b", "running", 10))).toBe(true);
    noteBackupRun(run("b", "running", 40));
    expect(entries()).toHaveLength(1);
    expect(entries()[0]).toMatchObject({ kind: "save_backup", outcome: "running", addr: "192.0.2.10", bytes: 40, totalBytes: 100 });
    // The next one began between two looks.
    noteBackupRun(run("c", "running", 1));
    expect(entries().map((e) => e.engineRun)).toEqual(["c"]);
    expect(noteBackupRun(run("c", "done", 100))).toBe(false);
    expect(entries()).toEqual([]);
    expect(useActivity.getState().stoppable).toEqual({});
  });

  it("has a Stop, and is not remembered as cut off when the app closes", () => {
    noteBackupRun(run("b", "running", 10));
    stopActivity(entries()[0].id);
    expect(cancel).toHaveBeenCalledOnce();
    expect(loadEntries(JSON.stringify(entries()), Date.now())).toEqual([]);
  });
});
