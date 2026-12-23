import { describe, expect, it } from "vitest";

import type { ActivityEntry } from "../lib/activity";
import { firstOf, pctOf } from "./HomeNow";

const job = (id: string, over: Partial<ActivityEntry> = {}): ActivityEntry => ({ id, kind: "upload", label: id, startedAt: 0, endedAt: null, outcome: "running", ...over });

describe("what runs now, on Home", () => {
  it("puts the job that says how far it is in front", () => {
    expect(firstOf([])).toBeNull();
    expect(firstOf([job("helper"), job("upload", { totalBytes: 10, bytes: 1 })])?.id).toBe("upload");
    expect(firstOf([job("a"), job("b")])?.id).toBe("a");
  });

  it("the number is whole, and not 100 while it still runs", () => {
    expect(pctOf({})).toBeNull();
    expect(pctOf({ bytes: 429, totalBytes: 1000 })).toBe(42);
    expect(pctOf({ bytes: 1000, totalBytes: 1000 })).toBe(99);
  });
});
