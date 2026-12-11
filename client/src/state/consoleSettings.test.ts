import { beforeEach, describe, expect, it, vi } from "vitest";

const { storage, getTransferSettings, setWakeForUploads } = vi.hoisted(() => {
  const map = new Map<string, string>();
  return {
    storage: map,
    getTransferSettings: vi.fn(async () => ({ bandwidthCapMbps: null, wakeForUploads: false })),
    setWakeForUploads: vi.fn(async () => ({ bandwidthCapMbps: null, wakeForUploads: false })),
  };
});
vi.mock("../lib/safeStorage", async (original) => ({
  ...(await original<typeof import("../lib/safeStorage")>()),
  safeGetItem: (k: string) => storage.get(k) ?? null,
  safeSetItem: (k: string, v: string) => void storage.set(k, v),
}));
vi.mock("../api/engine", async (original) => ({ ...(await original<typeof import("../api/engine")>()), getTransferSettings, setWakeForUploads }));

import { CONSOLE_SETTINGS_KEY, consoleSettings, moveConsoleSettings, parseConsoleSettings, useConsoleSettingsStore } from "./consoleSettings";
import { useSettings } from "./settings";

const A = "192.168.1.5";
const B = "192.168.1.6";

describe("one PS4's own settings", () => {
  beforeEach(() => {
    storage.clear();
    useConsoleSettingsStore.setState({ byConsole: {} });
    useSettings.setState({ restAfterJobs: false, keepPs4Awake: "off" });
  });

  it("starts with what was set for every PS4 before, and changes for one alone", () => {
    useSettings.setState({ restAfterJobs: true, keepPs4Awake: "always" });
    for (const a of [A, B]) expect(consoleSettings(a)).toMatchObject({ restAfterJobs: true, keepPs4Awake: "always" });
    useConsoleSettingsStore.getState().set(A, { restAfterJobs: false });
    expect(consoleSettings(A)).toMatchObject({ restAfterJobs: false, keepPs4Awake: "always" });
    expect(consoleSettings(B).restAfterJobs).toBe(true);
    // A port in the address is not another PS4.
    expect(consoleSettings(`${A}:9130`).restAfterJobs).toBe(false);
    expect(parseConsoleSettings(storage.get(CONSOLE_SETTINGS_KEY)!)).toEqual({ [A]: { restAfterJobs: false } });
  });

  it("sends nothing to a PS4 by itself until it is turned on", () => {
    expect(consoleSettings(A)).toMatchObject({ autoBringUp: false, reconnect: false, updateHelper: false, bringUpPlaylist: "" });
  });

  it("reads only what is well formed", () => {
    expect(parseConsoleSettings("nope")).toEqual({});
    expect(parseConsoleSettings("[1]")).toEqual({});
    expect(parseConsoleSettings(JSON.stringify({ [A]: { restAfterJobs: "yes", keepPs4Awake: "often", autoBringUp: true, other: 1 }, [B]: null }))).toEqual({
      [A]: { autoBringUp: true },
      [B]: {},
    });
  });

  it("goes along to a PS4's new address, the engine's part too", async () => {
    useConsoleSettingsStore.getState().set(A, { autoBringUp: true });
    moveConsoleSettings(A, B);
    expect(consoleSettings(B).autoBringUp).toBe(true);
    expect(consoleSettings(A).autoBringUp).toBe(false);
    await vi.waitFor(() => expect(setWakeForUploads).toHaveBeenCalledWith(false, B, { quiet: true }));
    expect(getTransferSettings).toHaveBeenCalledWith({ quiet: true }, A);
  });
});
