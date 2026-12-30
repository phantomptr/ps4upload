/**
 * The network check's advice: the engine's facts (this computer's link, the PS4's reply time)
 * and the speed test's figures, turned into a few plain findings. Never a guess: what could not
 * be read says so. lib/netDoctor.test.ts covers it.
 */
import type { NetDoctor, SpeedTest } from "../api/engine";
import { formatSpeed } from "./format";

export type FindingTone = "good" | "warn" | "bad" | "info";

export interface Finding {
  tone: FindingTone;
  key: string;
  params?: Record<string, string | number>;
}

const MIB = 1024 * 1024;
/** Below this an upload is slow for a home network. */
export const SLOW_BPS = 5 * MIB;
/** At or above this, a home network is doing well. */
export const FAST_BPS = 25 * MIB;
/** A reply slower than this on a home network points at busy Wi-Fi. */
export const SLOW_REPLY_MS = 40;

/** The speed test's sizes, MiB. */
export const TEST_SIZES: readonly number[] = [32, 128, 512];

/** The findings, worst first. `limitMbps`: the upload speed limit set (the test ignores it). */
export function netAdvice(d: NetDoctor | null, t: SpeedTest | null, limitMbps: number | null): Finding[] {
  const out: Finding[] = [];
  if (d) {
    const h = d.host;
    switch (h.skip) {
      case "container":
        out.push({ tone: "info", key: "net_container" });
        break;
      case "mobile":
        out.push({ tone: "info", key: "net_mobile" });
        break;
      case "no_route":
      case "unreadable":
        out.push({ tone: "info", key: "net_link_unknown" });
        break;
      default:
        switch (h.kind) {
          case "wifi":
            out.push({ tone: "warn", key: "net_wifi_computer" });
            break;
          case "vpn":
            out.push({ tone: "bad", key: "net_vpn" });
            break;
          case "virtual":
            out.push({ tone: "info", key: "net_virtual" });
            break;
          case "wired":
            if (h.linkMbps !== undefined && h.linkMbps <= 100)
              out.push({ tone: "warn", key: "net_slow_cable", params: { mbps: h.linkMbps } });
            else out.push({ tone: "good", key: "net_cable_ok" });
            break;
          case "unknown":
            out.push({ tone: "info", key: "net_link_unknown" });
        }
    }
    if (d.replySamples === 0) out.push({ tone: "bad", key: "net_no_reply" });
    else if (d.replyMs !== undefined && d.replyMs > SLOW_REPLY_MS)
      out.push({ tone: "warn", key: "net_slow_replies", params: { ms: d.replyMs } });
    else if (d.replyMs !== undefined) out.push({ tone: "good", key: "net_replies_ok", params: { ms: d.replyMs } });
  }
  if (t && t.state === "done" && t.upBps !== undefined) {
    const speed = formatSpeed(t.upBps);
    if (t.upBps < SLOW_BPS) out.push({ tone: "warn", key: "net_up_slow", params: { speed } });
    else if (t.upBps < FAST_BPS) out.push({ tone: "info", key: "net_up_ok", params: { speed } });
    else out.push({ tone: "good", key: "net_up_fast", params: { speed } });
  }
  // Also after a test that failed or was stopped: the file stayed there all the same.
  if (t?.cleaned === false) out.push({ tone: "warn", key: "net_not_cleaned" });
  if (limitMbps) out.push({ tone: "info", key: "net_limit_note", params: { mbps: limitMbps } });
  if (d || t) out.push({ tone: "info", key: "net_ps4_side" });
  const rank: Record<FindingTone, number> = { bad: 0, warn: 1, info: 2, good: 3 };
  return out.map((f, i) => ({ f, i })).sort((a, b) => rank[a.f.tone] - rank[b.f.tone] || a.i - b.i).map((x) => x.f);
}

/** How far a running test is, 0 to 100 (each way is half). */
export function testPercent(t: SpeedTest): number {
  if (t.state !== "running" || t.bytes <= 0) return t.state === "done" ? 100 : 0;
  const part = Math.min(1, t.moved / t.bytes);
  if (t.phase === "upload") return Math.round(part * 50);
  if (t.phase === "download") return Math.round(50 + part * 50);
  return t.phase === "cleanup" ? 100 : 0;
}
