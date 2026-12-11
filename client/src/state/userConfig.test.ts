import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../lib/desktop", () => ({ isDesktopApp: () => true }));
const store = vi.hoisted(() => new Map<string, string>());
const listeners = vi.hoisted(() => new Set<(k: string) => void>());
vi.mock("../lib/safeStorage", () => {
  const wrote = (k: string) => listeners.forEach((f) => f(k));
  return {
    safeGetItem: (k: string) => store.get(k) ?? null,
    safeSetItem: (k: string, v: string) => (store.set(k, v), wrote(k)),
    safeRemoveItem: (k: string) => (store.delete(k), wrote(k)),
    closeStorage: () => {},
    onStorageWrite: (f: (k: string) => void) => (listeners.add(f), () => listeners.delete(f)),
  };
});
import { RESTORED_KEY } from "../lib/settingsBackup";
import { safeSetItem } from "../lib/safeStorage";
import { useConsolesStore } from "./consoles";
import { useLangStore } from "./lang";
import { DEFAULT_SETTINGS, useSettings } from "./settings";
import { hydrateFromUserConfig, snapshot, startUserConfig, type SettingsFile } from "./userConfig";

let file: SettingsFile | null | Error;
const saved = () => invoke.mock.calls.filter((c) => c[0] === "user_config_save").map((c) => (c[1] as { config: SettingsFile }).config);
let stop = () => {};

beforeEach(() => {
  vi.useFakeTimers();
  store.clear();
  listeners.clear();
  useSettings.setState({ ...DEFAULT_SETTINGS });
  useConsolesStore.setState({ consoles: [], selected: null });
  useLangStore.setState({ lang: "en" });
  file = null;
  invoke.mockReset().mockImplementation(async (cmd: string) => {
    if (cmd !== "user_config_load") return undefined;
    if (file instanceof Error) throw file;
    return file;
  });
  stop = startUserConfig();
});
afterEach(() => {
  stop();
  vi.useRealTimers();
});

describe("the settings file", () => {
  it("is written 300 ms after a change, once for a burst, and not for what is no setting", async () => {
    useSettings.getState().set({ theme: "light" });
    useSettings.getState().set({ theme: "oled" });
    safeSetItem("ps4upload.activity.v1", "[]");
    await vi.advanceTimersByTimeAsync(299);
    expect(saved()).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(2);
    expect(saved().map((c) => c.theme)).toEqual(["oled"]);
    safeSetItem("ps4upload.activity.v1", "[1]");
    await vi.advanceTimersByTimeAsync(1000);
    expect(saved()).toHaveLength(1);
    safeSetItem("ps4upload.rp_prefs.v1", "{}");
    await vi.advanceTimersByTimeAsync(301);
    expect(saved()[1].more).toEqual({ "ps4upload.rp_prefs.v1": "{}" });
  });

  it("holds no secret", () => {
    safeSetItem("ps4upload.rooms.passes", "hush");
    safeSetItem("ps4upload.join.token.x", "hush");
    expect(JSON.stringify(snapshot())).not.toContain("hush");
  });

  it("is written at the first start", async () => {
    await hydrateFromUserConfig();
    expect(saved()).toHaveLength(1);
  });

  it("brings everything back after a storage reset", async () => {
    file = {
      theme: "light",
      lang: "de",
      ui_scale: 1.25,
      consoles: [{ addr: "192.0.2.1", name: "Pro" }, { addr: "192.0.2.2" }],
      ps4_host: "192.0.2.2",
      shared: { "nav.pinned": '["/files"]', "power.rest_after_jobs": "true", "saves.folder": "/b" },
      more: { "ps4upload.tray.v1": '{"close":true}', "ps4upload.not.a.setting": "x" },
    };
    await hydrateFromUserConfig();
    expect(useSettings.getState()).toMatchObject({ theme: "light", uiScale: 1.25, pinnedNav: ["/files"], restAfterJobs: true });
    expect(useLangStore.getState().lang).toBe("de");
    expect(useConsolesStore.getState()).toMatchObject({ selected: "192.0.2.2" });
    expect(useConsolesStore.getState().consoles).toHaveLength(2);
    expect(store.get("ps4upload.saves.backupFolder")).toBe("/b");
    expect(store.get("ps4upload.tray.v1")).toBe('{"close":true}');
    expect(store.has("ps4upload.not.a.setting")).toBe(false);
  });

  it("an edit by hand wins for this device's looks, not over a shared setting the app has", async () => {
    useSettings.getState().set({ restAfterJobs: true, startFolder: "/data", theme: "dark" });
    useConsolesStore.getState().add("192.0.2.9");
    file = { theme: "peach", shared: { "files.start": "/old" }, consoles: [{ addr: "192.0.2.1" }] };
    await hydrateFromUserConfig();
    expect(useSettings.getState()).toMatchObject({ theme: "peach", startFolder: "/data", restAfterJobs: true });
    expect(useConsolesStore.getState().consoles).toEqual([{ addr: "192.0.2.9", name: undefined }]);
  });

  it("a damaged file or one full of nonsense changes nothing", async () => {
    file = new Error("parse");
    await hydrateFromUserConfig();
    file = { theme: "rose", lang: "xx", ui_scale: "big", shared: [], consoles: "x", accessibility: 3 } as unknown as SettingsFile;
    await hydrateFromUserConfig();
    expect(useSettings.getState()).toMatchObject({ theme: "dark", uiScale: 1 });
    expect(useLangStore.getState().lang).toBe("en");
  });

  it("is not put over settings that were just restored", async () => {
    store.set(RESTORED_KEY, "1");
    useSettings.setState({ uiScale: 1.1 });
    file = { theme: "light" };
    await hydrateFromUserConfig();
    expect(useSettings.getState().theme).toBe("dark");
    expect(store.has(RESTORED_KEY)).toBe(false);
    expect(saved()).toHaveLength(1);
  });
});
