import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "../lib/activity";
import { runningWords } from "./keepAwake";

const entry = (over: Partial<ActivityEntry>): ActivityEntry => ({
  id: "1",
  kind: "upload",
  label: "game.pkg",
  startedAt: 0,
  endedAt: null,
  outcome: "running",
  ...over,
});
const t = (k: string) => k;

describe("what keeps the device awake", () => {
  it("is anything that runs, named", () => {
    expect(runningWords([entry({ outcome: "done" }), entry({ kind: "download", label: "save.zip" })], t)).toBe(
      "activity_kind_download: save.zip",
    );
  });

  it("is nothing once everything ended", () => {
    expect(runningWords([], t)).toBeNull();
    expect(runningWords([entry({ outcome: "done" }), entry({ outcome: "failed" }), entry({ outcome: "stopped" })], t)).toBeNull();
  });
});
