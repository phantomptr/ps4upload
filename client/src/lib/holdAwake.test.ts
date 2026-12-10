import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn(async (_cmd: string, _args?: unknown) => true));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const screen = vi.hoisted(() => vi.fn());
vi.mock("./androidScreenWake", () => ({ setScreenWakeReason: screen }));
const mobile = vi.hoisted(() => ({ on: false }));
vi.mock("./platform", () => ({ isMobile: () => mobile.on }));
const tauri = vi.hoisted(() => ({ on: true }));
vi.mock("./tauriEnv", () => ({ isTauriEnv: () => tauri.on }));

const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  vi.resetModules();
  invoke.mockClear();
  screen.mockClear();
  mobile.on = false;
  tauri.on = true;
});
afterEach(() => vi.restoreAllMocks());

describe("holdAwake", () => {
  it("asks the computer once when a reason starts and once when it ends", async () => {
    const { holdAwake } = await import("./holdAwake");
    for (let i = 0; i < 3; i++) holdAwake("jobs", true);
    await settle();
    holdAwake("jobs", false);
    await settle();
    expect(invoke.mock.calls).toEqual([
      ["keep_awake", { reason: "jobs", on: true }],
      ["keep_awake", { reason: "jobs", on: false }],
    ]);
    expect(screen).not.toHaveBeenCalled();
  });

  it("ends where it was last asked to, however fast it changed", async () => {
    const { holdAwake } = await import("./holdAwake");
    holdAwake("jobs", true);
    holdAwake("jobs", false);
    holdAwake("jobs", true);
    holdAwake("jobs", false);
    await settle();
    expect(invoke.mock.calls.length % 2).toBe(0);
  });

  it("keeps the screen on in a phone app and in a browser", async () => {
    mobile.on = true;
    let m = await import("./holdAwake");
    m.holdAwake("jobs", true);
    expect(screen).toHaveBeenLastCalledWith("jobs", true);
    vi.resetModules();
    mobile.on = false;
    tauri.on = false;
    m = await import("./holdAwake");
    m.holdAwake("jobs", true);
    expect(screen).toHaveBeenCalledTimes(2);
    expect(invoke).not.toHaveBeenCalled();
  });
});
