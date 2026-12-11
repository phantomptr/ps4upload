import { describe, expect, it, vi } from "vitest";

import { closeRunningGameFirst, SETTLE_AFTER_CLOSE_MS, type RunningGame } from "./launchSwap";

function deps(over: Partial<Parameters<typeof closeRunningGameFirst>[1]> = {}, first: RunningGame | null = { titleId: "CUSA00001" }) {
  let running = first;
  const slept: number[] = [];
  const d = {
    running: vi.fn(async () => running),
    confirm: vi.fn(async () => true),
    close: vi.fn(async () => {
      running = null;
      return true;
    }),
    sleep: vi.fn(async (ms: number) => void slept.push(ms)),
    ...over,
  };
  return { d, slept };
}

describe("starting a game while another one is running", () => {
  it("starts straight away when nothing else is running", async () => {
    const { d } = deps({}, null);
    expect(await closeRunningGameFirst("CUSA00002", d)).toBe("clear");
    expect(d.confirm).not.toHaveBeenCalled();
  });

  it("starts nothing when that game runs already", async () => {
    const { d } = deps();
    expect(await closeRunningGameFirst("CUSA00001", d)).toBe("running");
    expect(d.close).not.toHaveBeenCalled();
  });

  it("asks, closes the running game, waits for it to go, then lets the console settle", async () => {
    const { d, slept } = deps();
    expect(await closeRunningGameFirst("CUSA00002", d)).toBe("closed");
    expect(d.confirm).toHaveBeenCalledWith({ titleId: "CUSA00001" });
    // The settle wait is the last thing before the launch.
    expect(slept[slept.length - 1]).toBe(SETTLE_AFTER_CLOSE_MS);
  });

  it("asks also when the helper can't tell which game it is", async () => {
    const { d } = deps({}, { titleId: null });
    expect(await closeRunningGameFirst("CUSA00002", d)).toBe("closed");
    expect(d.confirm).toHaveBeenCalledTimes(1);
  });

  it("starts nothing when the user says no, or the running game stays", async () => {
    const no = deps({ confirm: vi.fn(async () => false) }).d;
    expect(await closeRunningGameFirst("CUSA00002", no)).toBe("cancelled");
    expect(no.close).not.toHaveBeenCalled();
    expect(await closeRunningGameFirst("CUSA00002", deps({ close: vi.fn(async () => false) }).d)).toBe("close_failed");
    expect(await closeRunningGameFirst("CUSA00002", deps({ close: vi.fn(async () => true) }).d)).toBe("close_failed");
  });

  it("looks again when the first read fails, so a blip does not launch over a running game", async () => {
    let first = true;
    const { d } = deps();
    const read = d.running;
    const running = vi.fn(async () => {
      if (first) {
        first = false;
        throw new Error("blip");
      }
      return read();
    });
    expect(await closeRunningGameFirst("CUSA00002", { ...d, running })).toBe("closed");
  });
});
