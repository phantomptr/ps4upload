import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "../lib/activity";
import { activityDetails } from "./Activity";

const tr = (key: string) => key;
const entry = (over: Partial<ActivityEntry> = {}): ActivityEntry => ({
  id: "1",
  kind: "upload",
  label: "game.pkg",
  startedAt: 0,
  endedAt: 10_000,
  outcome: "done",
  ...over,
});
const rows = (e: ActivityEntry, took: number | null) =>
  Object.fromEntries(activityDetails(e, { tr, when: "then", took }).filter(([, v]) => v));

describe("one activity's details", () => {
  it("say how much of how much went, how fast, and how it ended", () => {
    const r = rows(entry({ outcome: "stopped", bytes: 512 * 1024 * 1024, totalBytes: 1024 * 1024 * 1024 }), 10);
    expect(r.activity_detail_progress).toMatch(/\/.*\(50%\)$/);
    expect(r.activity_detail_speed).toMatch(/\/s$/);
    expect(r.activity_filter_result).toBe("activity_outcome_stopped");
  });

  it("leave out what the entry does not carry", () => {
    const r = rows(entry({ outcome: "running", endedAt: null }), null);
    expect(r.activity_detail_progress).toBeUndefined();
    expect(r.activity_detail_speed).toBeUndefined();
    expect(r.activity_detail_duration).toBeUndefined();
    // A finished one shows its whole size, not a fraction.
    expect(rows(entry({ bytes: 2048, totalBytes: 2048 }), 4).activity_detail_progress).not.toContain("/");
  });
});
