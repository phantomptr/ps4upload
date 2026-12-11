import { beforeEach, describe, expect, it, vi } from "vitest";

const raw = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => raw(...a) }));

const { PadLight, PadRumble, nativePadStats } = await import("./padOutput");

const flush = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  raw.mockReset();
  raw.mockResolvedValue(undefined);
});

describe("PadRumble", () => {
  it("takes no answer as final: refused while no pad is open, taken once one is, refused again when it goes", async () => {
    const pad = new PadRumble();
    raw.mockResolvedValue(false);
    await expect(pad.rumble(200, 0)).resolves.toBe(false);
    raw.mockResolvedValue(true);
    await expect(pad.rumble(150, 30)).resolves.toBe(true);
    expect(raw).toHaveBeenLastCalledWith("pad_dualsense_rumble", { strong: 150, weak: 30 });
    raw.mockResolvedValue(false);
    await expect(pad.rumble(100, 0)).resolves.toBe(false);
    raw.mockRejectedValue(new Error("no such command"));
    await expect(pad.rumble(10, 10)).resolves.toBe(false);
    raw.mockResolvedValue(undefined);
    pad.stop();
  });

  it("renews a held level, so a pad opened while it is held gets it, and stops at the end", async () => {
    vi.useFakeTimers();
    try {
      const pad = new PadRumble();
      raw.mockResolvedValue(false);
      await expect(pad.rumble(120, 40)).resolves.toBe(false);
      // The pad is opened while the game holds the level: the next renewal reaches it.
      raw.mockResolvedValue(true);
      await vi.advanceTimersByTimeAsync(1000);
      expect(raw).toHaveBeenCalledTimes(2);
      expect(raw).toHaveBeenLastCalledWith("pad_dualsense_rumble", { strong: 120, weak: 40 });
      pad.stop();
      expect(raw).toHaveBeenLastCalledWith("pad_dualsense_reset");
      const stopped = raw.mock.calls.length;
      await vi.advanceTimersByTimeAsync(10_000);
      expect(raw.mock.calls.length).toBe(stopped);
    } finally {
      vi.useRealTimers();
    }
  });
});

// The console sends its light-bar colour many times a second; the app is handed changes.
describe("PadLight", () => {
  it("hands the app only a change, the same colour again once a second, and clamps", () => {
    let t = 0;
    const light = new PadLight(() => t);
    raw.mockResolvedValue(true);
    expect(light.light([0, 0, 64])).toBe(true);
    for (let i = 0; i < 100; i++) {
      t += 5;
      expect(light.light([0, 0, 64])).toBe(false);
    }
    expect(raw).toHaveBeenCalledTimes(1);
    expect(raw).toHaveBeenLastCalledWith("pad_dualsense_light", { r: 0, g: 0, b: 64 });
    t = 1000;
    expect(light.light([0, 0, 64])).toBe(true);
    expect(light.light([300, -4, 12.6])).toBe(true);
    expect(raw).toHaveBeenLastCalledWith("pad_dualsense_light", { r: 255, g: 0, b: 13 });
    expect(raw).toHaveBeenCalledTimes(3);
  });

  it("leaves the pad's own light alone until the console names a colour", () => {
    const light = new PadLight(() => 0);
    raw.mockResolvedValue(true);
    expect(light.light([0, 0, 0])).toBe(false);
    expect(light.light([0, 0, 0])).toBe(false);
    expect(raw).not.toHaveBeenCalled();
    expect(light.light([255, 0, 0])).toBe(true);
    // A game turning the light off after a colour is passed on.
    expect(light.light([0, 0, 0])).toBe(true);
    expect(raw).toHaveBeenLastCalledWith("pad_dualsense_light", { r: 0, g: 0, b: 0 });
  });

  it("does not throw when the app has no such command", async () => {
    raw.mockRejectedValue(new Error("no such command"));
    expect(new PadLight().light([1, 2, 3])).toBe(true);
    await flush();
  });

  it("hands the console's player number over, and again with each colour handed over", () => {
    let t = 0;
    const light = new PadLight(() => t);
    raw.mockResolvedValue(true);
    light.player(1.5);
    light.player(-1);
    expect(raw).not.toHaveBeenCalled();
    light.player(2);
    expect(raw).toHaveBeenLastCalledWith("pad_dualsense_player", { index: 2 });
    light.light([1, 2, 3]);
    expect(raw).toHaveBeenCalledWith("pad_dualsense_light", { r: 1, g: 2, b: 3 });
    expect(raw).toHaveBeenLastCalledWith("pad_dualsense_player", { index: 2 });
    t = 5;
    raw.mockClear();
    light.light([1, 2, 3]);
    expect(raw).not.toHaveBeenCalled();
  });
});

describe("outside the desktop app", () => {
  it("has no reader to ask", async () => {
    expect(await nativePadStats()).toBeNull();
    expect(raw).not.toHaveBeenCalled();
  });
});
