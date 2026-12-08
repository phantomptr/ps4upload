import { describe, expect, it } from "vitest";
import { compareVersions } from "./version";

describe("compareVersions", () => {
  it("orders by number, not text", () => {
    expect(compareVersions("0.1.0", "0.1.0")).toBe(0);
    expect(compareVersions("0.9.0", "0.10.0")).toBeLessThan(0);
    expect(compareVersions("v1.2", "1.1.9")).toBeGreaterThan(0);
    expect(compareVersions("0.1.0-dev", "0.1.0")).toBe(0);
    expect(compareVersions("unknown", "0.1.0")).toBeNull();
  });
});
