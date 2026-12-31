import { describe, expect, it } from "vitest";
import { parseNetDoctor, parseSpeedTest } from "../api/engine";
import { netAdvice, testPercent } from "./netDoctor";

const doctor = (host: Record<string, unknown>, reply_ms: number | null = 2, reply_samples = 5) =>
  parseNetDoctor({ host, in_container: false, reply_ms, reply_samples });

const keys = (d: ReturnType<typeof doctor> | null, t: ReturnType<typeof parseSpeedTest> | null = null, limit: number | null = null) =>
  netAdvice(d, t, limit).map((f) => f.key);

describe("network advice", () => {
  it("names this computer's link", () => {
    expect(keys(doctor({ kind: "wifi" }))).toContain("net_wifi_computer");
    expect(keys(doctor({ kind: "vpn" }))[0]).toBe("net_vpn");
    expect(keys(doctor({ kind: "wired", link_mbps: 100 }))).toContain("net_slow_cable");
    expect(keys(doctor({ kind: "wired", link_mbps: 1000 }))).toContain("net_cable_ok");
    expect(keys(doctor({ kind: "virtual" }))).toContain("net_virtual");
    expect(keys(doctor({ kind: "unknown", skip: "container" }))).toContain("net_container");
    expect(keys(doctor({ kind: "unknown", skip: "unreadable" }))).toContain("net_link_unknown");
  });

  it("judges the reply time, and says when nothing answers", () => {
    expect(keys(doctor({ kind: "wired" }, 2))).toContain("net_replies_ok");
    expect(keys(doctor({ kind: "wired" }, 80))).toContain("net_slow_replies");
    expect(keys(doctor({ kind: "wired" }, null, 0))[0]).toBe("net_no_reply");
  });

  it("judges the speed test, and notes the limit and the PS4's side", () => {
    const t = (up: number, cleaned = true) => parseSpeedTest({ id: "n", state: "done", phase: "done", bytes: 1, up_bps: up, down_bps: up, cleaned });
    expect(keys(null, t(1024 * 1024))).toContain("net_up_slow");
    expect(keys(null, t(10 * 1024 * 1024))).toContain("net_up_ok");
    expect(keys(null, t(60 * 1024 * 1024))).toContain("net_up_fast");
    expect(keys(null, t(60 * 1024 * 1024, false))).toContain("net_not_cleaned");
    // Stopped or failed: the file is there all the same.
    for (const state of ["cancelled", "failed"])
      expect(keys(null, parseSpeedTest({ id: "n", state, phase: "done", bytes: 1, cleaned: false }))).toContain("net_not_cleaned");
    expect(keys(null, parseSpeedTest({ id: "n", state: "running", phase: "upload", bytes: 1, cleaned: null }))).not.toContain("net_not_cleaned");
    expect(keys(null, t(60 * 1024 * 1024), 5)).toContain("net_limit_note");
    expect(keys(null, t(60 * 1024 * 1024))).toContain("net_ps4_side");
    expect(keys(null, null)).toEqual([]);
  });

  it("puts the worst first", () => {
    const f = netAdvice(doctor({ kind: "wired", link_mbps: 1000 }, null, 0), null, null);
    expect(f[0].tone).toBe("bad");
    expect(f[f.length - 1].tone).toBe("good");
  });

  it("follows a running test, half each way", () => {
    const t = (phase: string, moved: number) => parseSpeedTest({ id: "n", state: "running", phase, bytes: 100, moved });
    expect(testPercent(t("preparing", 0))).toBe(0);
    expect(testPercent(t("upload", 50))).toBe(25);
    expect(testPercent(t("download", 50))).toBe(75);
    expect(testPercent(parseSpeedTest({ state: "done", bytes: 1 }))).toBe(100);
  });
});
