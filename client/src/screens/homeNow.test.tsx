import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { ActivityEntry } from "../lib/activity";
import { firstOf, OtherJobs, pctOf } from "./HomeNow";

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

  it("the other jobs get a line each, up to four, with how far they are", () => {
    const lines = (jobs: ActivityEntry[]) => renderToStaticMarkup(<OtherJobs jobs={jobs} />);
    expect(lines([])).toBe("");
    const html = lines([job("game.pkg", { totalBytes: 10, bytes: 4 }), job("helper")]);
    expect(html.match(/home-now-line/g)).toHaveLength(2);
    expect(html).toContain("game.pkg");
    expect(html.match(/%<\/span>/g)).toHaveLength(1);
    expect(html).toContain("40%");
    expect(lines(["a", "b", "c", "d", "e"].map((id) => job(id))).match(/home-now-line/g)).toHaveLength(4);
  });
});
