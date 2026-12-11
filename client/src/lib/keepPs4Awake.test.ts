import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "./activity";
import { keepPs4AwakeTargets } from "./keepPs4Awake";

const A = "10.0.0.1";
const B = "10.0.0.2";
const up = { [A]: { light: "up" as const }, [B]: { light: "up" as const } };
const job = (over: Partial<ActivityEntry>): ActivityEntry => ({
  id: "1",
  kind: "upload",
  label: "x",
  addr: A,
  startedAt: 0,
  endedAt: null,
  outcome: "running",
  ...over,
});

describe("the PS4s kept out of rest mode", () => {
  it("are the ones a job runs on", () => {
    expect(keepPs4AwakeTargets(() => "transfers", [A, B], up, [job({})], [])).toEqual([A]);
    for (const kind of ["install", "install_file", "copy", "move", "unzip", "save_backup"] as const) {
      expect(keepPs4AwakeTargets(() => "transfers", [A, B], up, [job({ kind })], []), kind).toEqual([A]);
    }
    // Both ends of a copy from one PS4 to another.
    expect(keepPs4AwakeTargets(() => "transfers", [A, B], up, [job({ kind: "copy_to_ps4", fromAddr: B })], [])).toEqual([A, B]);
    // Another device's job in the engine's queue.
    expect(keepPs4AwakeTargets(() => "transfers", [A, B], up, [], [{ addr: B, console: B, status: "running" }])).toEqual([B]);
  });

  it("are none once the jobs ended, or when it is turned off", () => {
    expect(keepPs4AwakeTargets(() => "transfers", [A], up, [job({ outcome: "done" })], [])).toEqual([]);
    expect(keepPs4AwakeTargets(() => "off", [A], up, [job({})], [])).toEqual([]);
    expect(keepPs4AwakeTargets(() => "transfers", [A], up, [], [{ addr: A, console: A, status: "paused" }])).toEqual([]);
  });

  it("are every one that answers, with Always, and never one at rest", () => {
    expect(keepPs4AwakeTargets(() => "always", [A, B], { ...up, [B]: { light: "down" } }, [], [])).toEqual([A]);
    expect(keepPs4AwakeTargets(() => "transfers", [A], { [A]: { light: "down" } }, [job({})], [])).toEqual([]);
  });
});
