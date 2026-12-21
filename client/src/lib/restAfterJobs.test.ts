import { describe, expect, it } from "vitest";
import { transferring } from "./restAfterJobs";

describe("the engine's transfers keep a PS4 awake", () => {
  const t = (addr: string, state: "queued" | "running" | "paused" | "done" | "failed" | "cancelled") => ({ addr, state });
  it("one that runs or waits its turn there, whoever started it", () => {
    expect(transferring("10.0.0.5", [t("10.0.0.5:9130", "running")])).toBe(true);
    expect(transferring("10.0.0.5", [t("10.0.0.5", "queued")])).toBe(true);
  });
  it("not one that ended, is paused, or is another PS4's", () => {
    expect(transferring("10.0.0.5", [t("10.0.0.5", "done"), t("10.0.0.5", "paused"), t("10.0.0.6", "running")])).toBe(false);
  });
});
