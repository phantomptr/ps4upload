import { describe, expect, it } from "vitest";
import type { CopyToCheck } from "../api/engine";
import { copySummary } from "./copyToPs4";

const item = (over: Partial<CopyToCheck> = {}): CopyToCheck => ({
  target: "/data/a",
  folder: false,
  files: 1,
  bytes: 60,
  links: 0,
  exists: false,
  replaceable: false,
  freeBytes: 100,
  fits: true,
  ...over,
});

describe("what a copy to another PS4 would do", () => {
  it("adds the items up", () => {
    const s = copySummary([item({ bytes: 30 }), item({ bytes: 40, files: 3, links: 2 })]);
    expect(s).toMatchObject({ files: 4, bytes: 70, links: 2, free: 100, fits: true, existing: [], blocked: false });
  });

  it("two items that fit alone may not fit together", () => {
    expect(copySummary([item(), item()]).fits).toBe(false);
    // Into a folder that is there, only what is new is written.
    expect(copySummary([item(), item({ folder: true, exists: true, replaceable: true })]).fits).toBe(true);
    expect(copySummary([item({ fits: false })]).fits).toBe(false);
  });

  it("says what is there already, and what can't be copied over", () => {
    const s = copySummary([item({ exists: true, replaceable: true, target: "/data/x" }), item({ bytes: 1 })]);
    expect(s.existing).toEqual(["/data/x"]);
    expect(s.blocked).toBe(false);
    expect(copySummary([item({ exists: true })]).blocked).toBe(true);
  });
});
