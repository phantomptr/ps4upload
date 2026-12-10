import { describe, expect, it } from "vitest";
import { EngineError } from "../api/engine";
import { AUTO_TRIES, EMPTY_RETRY_MS, nextScanIn, soleRunning } from "./discover";

const base = { found: [], error: null, tries: 1, saved: false, sinceOpenMs: 60_000 };

describe("looking again by itself", () => {
  it("only while nothing is found, and only a few times", () => {
    expect(nextScanIn(base)).toBe(EMPTY_RETRY_MS);
    expect(nextScanIn({ ...base, tries: AUTO_TRIES })).toBeNull();
    expect(nextScanIn({ ...base, found: [{ addr: "192.0.2.1" }] })).toBeNull();
    expect(nextScanIn({ ...base, saved: true })).toBeNull();
  });
  it("soon while the engine starts with the app", () => {
    const error = new EngineError("unreachable", "x");
    expect(nextScanIn({ ...base, error, sinceOpenMs: 2000, saved: true })).toBeLessThan(EMPTY_RETRY_MS);
    expect(nextScanIn({ ...base, error })).toBe(EMPTY_RETRY_MS);
  });
});

describe("the one to offer first", () => {
  const a = { addr: "192.0.2.1", helperRunning: true };
  const b = { addr: "192.0.2.2", helperRunning: true };
  const off = { addr: "192.0.2.3", helperRunning: false };
  it("is the only one whose helper runs", () => {
    expect(soleRunning([off, a], [])).toBe(a);
    expect(soleRunning([a, b], [])).toBeNull();
    expect(soleRunning([a, b], [b.addr])).toBe(a);
    expect(soleRunning([off, { addr: "192.0.2.4" }], [])).toBeNull();
    expect(soleRunning(null, [])).toBeNull();
  });
});
