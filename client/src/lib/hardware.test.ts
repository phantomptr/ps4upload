import { describe, expect, it } from "vitest";
import { healthChecks, linePoints, pushSample, tempRange, type HealthInput } from "./hardware";

describe("temperature history", () => {
  it("keeps the newest readings only", () => {
    let h = pushSample([], 1, { cpu: 50, soc: 49 }, 3);
    h = pushSample(h, 2, { cpu: 51, soc: null }, 3);
    h = pushSample(h, 3, { cpu: 52, soc: 50 }, 3);
    h = pushSample(h, 4, { cpu: 53, soc: 51 }, 3);
    expect(h.map((s) => s.at)).toEqual([2, 3, 4]);
    expect(h[0].soc).toBeNull();
  });

  it("widens a steady range to 10 °C and has none without readings", () => {
    expect(tempRange([{ at: 0, cpu: 50, soc: 50 }])).toEqual({ min: 45, max: 55 });
    expect(tempRange([{ at: 0, cpu: 40, soc: 70 }])).toEqual({ min: 40, max: 70 });
    expect(tempRange([{ at: 0, cpu: null, soc: null }])).toBeNull();
  });

  it("draws the newest reading at the right edge and skips gaps", () => {
    const pts = linePoints([40, null, 60], 100, 50, { min: 40, max: 60 }, 3);
    expect(pts).toBe("0.0,50.0 100.0,0.0");
    // Fewer readings than slots: they end at the right edge.
    expect(linePoints([50], 100, 50, { min: 40, max: 60 }, 3)).toBe("100.0,25.0");
  });
});

const base: HealthInput = {
  helper: { up: true, needsPairing: false, version: "0.0.2" },
  engineVersion: "0.0.2",
  internalFree: 100e9,
  lowSpaceBytes: 10e9,
  goldhen: true,
  savedPort: 9021,
  defaultPort: 9021,
};

const tones = (i: HealthInput) => Object.fromEntries(healthChecks(i).map((c) => [c.id, c.tone]));

describe("healthChecks", () => {
  it("is all good on a healthy PS4", () => {
    expect(tones(base)).toEqual({
      helper: "good",
      helper_version: "good",
      space: "good",
      goldhen: "good",
      loader_port: "good",
    });
  });

  it("says nearly full where the drive's bar is red, though more than the low mark is free", () => {
    // 11 GiB free of 803: the bar is red (99% used); "has room" beside it was wrong.
    const tight = healthChecks({ ...base, internalFree: 11 * 1024 ** 3, internalUsedPct: 99, nearlyFullPct: 90 });
    expect(tight.find((c) => c.id === "space")).toMatchObject({
      tone: "warn",
      key: "health_space_tight",
      params: { pct: 99 },
      fixTo: "/games",
    });
    const roomy = healthChecks({ ...base, internalFree: 400 * 1024 ** 3, internalUsedPct: 50, nearlyFullPct: 90 });
    expect(roomy.find((c) => c.id === "space")).toMatchObject({ tone: "good", key: "health_space_ok" });
  });

  it("gives a fix for each problem", () => {
    const checks = healthChecks({
      ...base,
      helper: { up: true, needsPairing: true, version: "0.0.1" },
      internalFree: 1e9,
      goldhen: false,
      savedPort: null,
    });
    const by = Object.fromEntries(checks.map((c) => [c.id, c]));
    expect(by.helper.key).toBe("health_helper_pair");
    expect(by.helper.fixTo).toBe("/connection");
    expect(by.helper_version.key).toBe("health_version_old");
    expect(by.helper_version.params).toEqual({ helper: "0.0.1", app: "0.0.2" });
    expect(by.space.tone).toBe("warn");
    expect(by.goldhen.fixKey).toBe("health_fix_goldhen");
    expect(by.loader_port).toMatchObject({ tone: "idle", params: { port: 9021 }, fixTo: "/payloads?tab=send" });
  });

  it("says a helper that is not running, or not known yet", () => {
    expect(healthChecks({ ...base, helper: { up: false, needsPairing: false } })[0]).toMatchObject({
      tone: "bad",
      key: "health_helper_down",
    });
    const unknown = tones({ ...base, helper: null, internalFree: null, goldhen: null });
    expect(unknown).toMatchObject({ helper: "idle", helper_version: "idle", space: "idle", goldhen: "idle" });
  });

  it("tells a helper newer than the app", () => {
    const c = healthChecks({ ...base, helper: { up: true, needsPairing: false, version: "0.1.0" } });
    expect(c[1]).toMatchObject({ key: "health_version_new", fixTo: "/faq?tab=whats-new" });
  });

  it("says when the PS4's clock is off, only when asked", () => {
    const base: HealthInput = {
      helper: { up: true, needsPairing: false },
      internalFree: null,
      lowSpaceBytes: 1,
      goldhen: null,
      savedPort: null,
      defaultPort: 9021,
    };
    expect(healthChecks(base).some((c) => c.id === "clock")).toBe(false);
    const clock = (s: number | null) => healthChecks({ ...base, clockOffsetS: s }).find((c) => c.id === "clock");
    expect(clock(null)?.tone).toBe("idle");
    expect(clock(30)?.tone).toBe("good");
    expect(clock(600)).toMatchObject({ tone: "warn", key: "health_clock_ahead", params: { minutes: 10 } });
    expect(clock(-3600)).toMatchObject({ tone: "warn", key: "health_clock_behind", params: { minutes: 60 } });
    // Off: a one-click fix from here.
    expect(clock(600)?.action).toBe("sync_clock");
    expect(clock(30)?.action).toBeUndefined();
  });

  it("says what leftover files there are, with a fix that lists them first, only when asked", () => {
    expect(healthChecks(base).some((c) => c.id === "junk")).toBe(false);
    const junk = (j: { count: number; size: string } | null) => healthChecks({ ...base, junk: j }).find((c) => c.id === "junk");
    expect(junk(null)?.tone).toBe("idle");
    expect(junk({ count: 0, size: "0 B" })).toMatchObject({ tone: "good", key: "health_junk_ok" });
    expect(junk({ count: 2, size: "1.5 GB" })).toMatchObject({
      tone: "warn",
      key: "health_junk_found",
      params: { count: 2, size: "1.5 GB" },
      action: "clean_junk",
    });
  });
});

import { getTemps, parseNexhen } from "../api/engine";

describe("what only a newer engine says", () => {
  const temps = (body: unknown) =>
    getTemps("192.0.2.10", { fetchImpl: async () => ({ ok: true, status: 200, text: async () => JSON.stringify(body) }) as Response });
  it("is the processor's use, left out when it is not said", async () => {
    expect(await temps({ cpu: 54, soc: 53, cpu_usage_pct: 37.6 })).toEqual({ cpu: 54, soc: 53, cpuUsage: 38 });
    expect(await temps({ cpu: 54, soc: 53, cpu_usage_pct: null })).toEqual({ cpu: 54, soc: 53 });
    expect(await temps({ cpu: 54, soc: 53, cpu_usage_pct: -1 })).toEqual({ cpu: 54, soc: 53 });
  });
  it("is nexHEN's fan target, when it holds one", () => {
    expect(parseNexhen({ running: true, fan_target: 65 }).fanTarget).toBe(65);
    expect(parseNexhen({ running: true, fan_target: 0 })).not.toHaveProperty("fanTarget");
    expect(parseNexhen({ running: true })).not.toHaveProperty("fanTarget");
  });
});
