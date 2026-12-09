import { describe, expect, it, vi } from "vitest";
import type { ActivityEntry } from "./activity";
import { busyOn, stopHelperFlow } from "./stopHelper";

const deps = (over: Partial<Parameters<typeof stopHelperFlow>[1]> = {}) => ({
  confirm: vi.fn(async () => true),
  busy: vi.fn(() => false),
  stop: vi.fn(async () => {}),
  ...over,
});

describe("stop helper", () => {
  it("asks first and stops nothing when the answer is no", async () => {
    const d = deps({ confirm: vi.fn(async () => false) });
    expect(await stopHelperFlow("192.0.2.4", d)).toEqual({ kind: "cancelled" });
    expect(d.stop).not.toHaveBeenCalled();
  });

  it("refuses while the app is doing something on that PS4", async () => {
    const d = deps({ busy: vi.fn(() => true) });
    expect(await stopHelperFlow("192.0.2.4", d)).toEqual({ kind: "busy" });
    expect(d.stop).not.toHaveBeenCalled();
  });

  it("stops, or says why it couldn't", async () => {
    const d = deps();
    expect(await stopHelperFlow(" 192.0.2.4 ", d)).toEqual({ kind: "stopped" });
    expect(d.stop).toHaveBeenCalledWith("192.0.2.4");
    const err = new Error("no answer");
    const f = deps({ stop: vi.fn(async () => Promise.reject(err)) });
    expect(await stopHelperFlow("192.0.2.4", f)).toEqual({ kind: "failed", error: err });
  });

  it("counts only running entries on the same PS4 as busy", () => {
    const e = (addr: string, endedAt: number | null) =>
      ({ id: addr, kind: "upload", label: "x", addr, startedAt: 1, endedAt, outcome: endedAt ? "done" : "running" }) as ActivityEntry;
    expect(busyOn([e("192.0.2.4", 5), e("192.0.2.9", null)], "192.0.2.4")).toBe(false);
    expect(busyOn([e("192.0.2.4", null)], "192.0.2.4")).toBe(true);
  });
});
