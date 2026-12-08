import { describe, expect, it } from "vitest";
import type { Transfer } from "../api/engine";
import { parseLimit, pressesFor } from "./transferControls";

const t = (id: string, state: Transfer["state"], extra: Partial<Transfer> = {}): Transfer => ({
  id,
  addr: "192.0.2.10",
  src: `/src/${id}`,
  dest: "/data",
  state,
  bytesDone: 0,
  bytesTotal: 0,
  filesDone: 0,
  filesTotal: 0,
  speedBps: 0,
  ...extra,
});

describe("parseLimit", () => {
  it("reads a number of MB/s, empty or 0 as no limit", () => {
    expect(parseLimit("")).toBeNull();
    expect(parseLimit("  ")).toBeNull();
    expect(parseLimit("0")).toBeNull();
    expect(parseLimit("12")).toBe(12);
    expect(parseLimit("2,5")).toBe(2.5);
    expect(parseLimit("abc")).toBeUndefined();
    expect(parseLimit("-1")).toBeUndefined();
    expect(parseLimit("1000000")).toBeUndefined();
  });
});

describe("pressesFor", () => {
  it("offers what fits each state", () => {
    const running = t("a", "running");
    expect(pressesFor(running, [running])).toEqual(["pause", "cancel"]);
    expect(pressesFor(t("b", "failed"), [])).toEqual(["retry"]);
    expect(pressesFor(t("b", "cancelled"), [])).toEqual(["retry"]);
    expect(pressesFor(t("b", "done"), [])).toEqual([]);
  });

  it("offers Send now only when another upload to the same PS4 is ahead", () => {
    const running = t("a", "running");
    const waiting = t("b", "queued");
    const paused = t("c", "paused");
    const all = [running, waiting, paused];
    expect(pressesFor(waiting, all)).toEqual(["send_now", "pause", "cancel"]);
    expect(pressesFor(paused, all)).toEqual(["resume", "send_now", "cancel"]);
    // Alone, or already sent now: nothing to jump.
    expect(pressesFor(waiting, [waiting])).toEqual(["pause", "cancel"]);
    expect(pressesFor(t("b", "queued", { sendNow: true }), all)).toEqual(["pause", "cancel"]);
    // Another PS4's upload is not in its way.
    const elsewhere = t("d", "running", { addr: "192.0.2.11" });
    expect(pressesFor(paused, [paused, elsewhere])).toEqual(["resume", "cancel"]);
  });
});
