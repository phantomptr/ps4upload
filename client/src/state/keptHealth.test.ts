import { beforeEach, describe, expect, it } from "vitest";
import { healthChecks, type HealthInput } from "../lib/hardware";
import { safeSetItem } from "../lib/safeStorage";
import { installStorage } from "../test-utils/storage";
import { keepHealth, KEPT_HEALTH_KEY, keptHealth, keptProblems } from "./keptHealth";

const A = "192.0.2.10";
const fine: HealthInput = {
  helper: { up: true, needsPairing: false, version: "14.0.14" },
  engineVersion: "14.0.14",
  internalFree: 9e11,
  lowSpaceBytes: 1e10,
  goldhen: true,
  savedPort: null,
  defaultPort: 9021,
  clockOffsetS: 0,
  junk: { count: 0, size: "0 B" },
};
const checks = (over: Partial<HealthInput> = {}) => healthChecks({ ...fine, ...over });

beforeEach(() => void installStorage());

describe("the last health check", () => {
  it("is kept with its time, and gives the problems without their buttons", () => {
    keepHealth(A, checks({ clockOffsetS: 600 }), 5);
    const kept = keptHealth(A)!;
    expect(kept.at).toBe(5);
    expect(keptProblems(kept).map((c) => [c.id, c.action])).toEqual([["clock", undefined]]);
    expect(keptHealth("192.0.2.11")).toBeNull();
  });

  it("is not replaced by one that is not whole", () => {
    keepHealth(A, checks({ clockOffsetS: 600 }), 5);
    keepHealth(A, checks({ helper: null }), 6);
    keepHealth(A, checks({ helper: { up: false, needsPairing: false } }), 6);
    keepHealth(A, checks({ junk: null }), 6);
    keepHealth(A, checks({ goldhen: null }), 6);
    expect(keptHealth(A)!.at).toBe(5);
    keepHealth(A, checks(), 7);
    expect(keptProblems(keptHealth(A)!)).toEqual([]);
  });

  it("remembers eight PS4s, the newest", () => {
    for (let i = 0; i < 10; i++) keepHealth(`192.0.2.${i}`, checks(), i);
    expect(keptHealth("192.0.2.1")).toBeNull();
    expect(keptHealth("192.0.2.2")).not.toBeNull();
  });

  it("reads a damaged store as nothing", () => {
    for (const bad of ["{", "null", `{"${A}":null}`, `{"${A}":{"at":1,"checks":[null]}}`]) {
      safeSetItem(KEPT_HEALTH_KEY, bad);
      expect(keptHealth(A)).toBeNull();
    }
  });
});
