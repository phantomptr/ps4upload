import { describe, it, expect, beforeEach, afterEach, vi } from "vitest";

import type { UpdateCheck, UpdateDownload } from "../api/update";
import { installStorage } from "../test-utils/storage";

// The desktop app: background download, the once-a-day notice and the tray hint.

const listeners = new Map<string, () => void>();

vi.mock("../lib/desktop", () => ({ isDesktopApp: () => true, openExternal: async () => {} }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: () => void) => {
    listeners.set(name, cb);
    return () => {};
  }),
}));
const engine = vi.hoisted(() => ({ transfers: [] as unknown[], session: "idle" }));
vi.mock("../api/engine", () => ({
  ENGINE_URL: "http://engine",
  onEngineFailure: () => () => {},
  listTransfers: async () => engine.transfers,
  listQueue: async () => ({ items: [] }),
}));
vi.mock("../api/goLive", () => ({ goLiveStatus: async () => ({ live: null }) }));
vi.mock("../api/remotePlay", () => ({ rpStatus: async () => ({ session: engine.session }) }));
vi.mock("./consoles", () => ({ useConsolesStore: { getState: () => ({ consoles: [{ addr: "192.0.2.10" }] }) } }));

vi.mock("../api/update", () => ({
  updateCheck: vi.fn(),
  updateDownload: vi.fn(),
  updateInstall: vi.fn(),
  updateInstallOnQuit: vi.fn(async () => true),
  updateLastInstall: vi.fn(async () => null),
  updateForgetFailure: vi.fn(async () => {}),
  updateOldDownloads: vi.fn(async () => ({ count: 0, bytes: 0 })),
  updateRemoveOldDownloads: vi.fn(async () => 0),
  updateCanSelfInstall: vi.fn(async () => true),
}));
vi.mock("./notifications", () => ({ pushNotification: vi.fn() }));
vi.mock("./settings", () => ({ useSettings: { getState: () => ({ systemNotify: true }) } }));
vi.mock("../lib/osNotify", () => ({
  appIsForeground: () => false,
  sendOsNotification: vi.fn(async () => {}),
}));

const result = (latest: string): UpdateCheck => ({
  available: true,
  current_version: "10.7.1",
  latest_version: latest,
  notes: "",
  pub_date: "",
  download_url: `https://github.com/x/PS4Upload-${latest}-win-x64.zip`,
  download_filename: `PS4Upload-${latest}-win-x64.zip`,
  sha256: "a".repeat(64),
});

const download = (
  latest: string,
  extra: Partial<UpdateDownload> = {},
): UpdateDownload => ({
  path: `C:\\u\\updates\\PS4Upload-${latest}-win-x64.zip`,
  bytes: 1,
  can_install: true,
  needs_password: false,
  ...extra,
});

/** Let the background download's awaits run (vitest's lazy imports take a while). */
const settle = () => new Promise((r) => setTimeout(r, 300));
const eventually = (check: () => void | Promise<void>) =>
  vi.waitFor(check, { timeout: 5000, interval: 20 });

const titles = async () => {
  const notes = await import("./notifications");
  return vi.mocked(notes.pushNotification).mock.calls.map((c) => `${c[1].titleKey} ${c[1].vars?.ver ?? ""}`);
};

describe("once-a-day update notice", () => {
  it("never twice for a version, at most once a day for any", async () => {
    const { shouldNotifyUpdate } = await import("./update");
    const day = 24 * 60 * 60 * 1000;
    const now = 10 * day;
    expect(shouldNotifyUpdate("10.7.2", null, null, now)).toBe(true);
    expect(shouldNotifyUpdate("10.7.2", "10.7.2", now - 3 * day, now)).toBe(
      false,
    );
    expect(
      shouldNotifyUpdate("10.7.3", "10.7.2", now - 2 * 60 * 60 * 1000, now),
    ).toBe(false);
    expect(shouldNotifyUpdate("10.7.3", "10.7.2", now - day, now)).toBe(true);
    // Written by a build without the timestamp: only the version counts.
    expect(shouldNotifyUpdate("10.7.3", "10.7.2", null, now)).toBe(true);
    // A clock set back does not hold the notice off for good.
    expect(shouldNotifyUpdate("10.7.3", "10.7.2", now + day, now)).toBe(true);
  });
});

describe("desktop background download", () => {
  beforeEach(async () => {
    installStorage();
    vi.resetModules();
    vi.clearAllMocks();
    listeners.clear();
    engine.transfers = [];
    engine.session = "idle";
    // The mocks outlive vi.resetModules: put back what a test changed.
    const api = await import("../api/update");
    vi.mocked(api.updateCanSelfInstall).mockResolvedValue(true);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("is wanted only with auto-check and install on quit on and nothing against it", async () => {
    const { backgroundDownloadWanted } = await import("./update");
    const base = {
      phase: { kind: "available" as const, result: result("10.7.3") },
      skippedVersion: null,
      lastInstall: null,
      autoCheckEnabled: true,
      installOnQuitEnabled: true,
      autoInstallEnabled: false,
    };
    expect(backgroundDownloadWanted(base)).toBe(true);
    expect(backgroundDownloadWanted({ ...base, autoCheckEnabled: false })).toBe(
      false,
    );
    expect(
      backgroundDownloadWanted({ ...base, installOnQuitEnabled: false }),
    ).toBe(false);
    // The automatic install downloads it itself.
    expect(
      backgroundDownloadWanted({ ...base, autoInstallEnabled: true }),
    ).toBe(false);
    expect(
      backgroundDownloadWanted({ ...base, skippedVersion: "10.7.3" }),
    ).toBe(false);
    expect(
      backgroundDownloadWanted({
        ...base,
        lastInstall: {
          version: "10.7.3",
          installed: false,
          message: "",
          new: false,
        },
      }),
    ).toBe(false);
    expect(
      backgroundDownloadWanted({
        ...base,
        phase: {
          kind: "available",
          result: { ...result("10.7.3"), download_url: "" },
        },
      }),
    ).toBe(false);
    expect(backgroundDownloadWanted({ ...base, phase: { kind: "idle" } })).toBe(
      false,
    );
  });

  it("downloads an update this copy installs quietly and says it is ready", async () => {
    const api = await import("../api/update");
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.3"));
    vi.mocked(api.updateDownload).mockResolvedValue(download("10.7.3"));
    const { useUpdateStore } = await import("./update");
    await useUpdateStore.getState().checkNow();
    await eventually(async () =>
      expect(await titles()).toEqual(["update_notif_ready_title 10.7.3"]),
    );
    expect(api.updateCanSelfInstall).toHaveBeenCalledWith(
      "PS4Upload-10.7.3-win-x64.zip",
    );
    expect(api.updateDownload).toHaveBeenCalledTimes(1);
    expect(useUpdateStore.getState().phase.kind).toBe("downloaded");
    // Armed for the quit.
    await eventually(() =>
      expect(api.updateInstallOnQuit).toHaveBeenCalledWith(
        download("10.7.3").path,
        "10.7.3",
      ),
    );
  });

  // A stream started after the download took the install off the quit, and nothing
  // looked again when it ended, so quitting did not install the update.
  it("takes the install off the quit while Remote Play streams, and puts it back after", async () => {
    const api = await import("../api/update");
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.3"));
    vi.mocked(api.updateDownload).mockResolvedValue(download("10.7.3"));
    const { useUpdateStore } = await import("./update");
    await useUpdateStore.getState().checkNow();
    await eventually(() =>
      expect(api.updateInstallOnQuit).toHaveBeenCalledWith(download("10.7.3").path, "10.7.3"),
    );
    // The app looks every few seconds, and at once when a job starts or ends: the latter here.
    const { useActivity } = await import("./activity");
    const poke = () => useActivity.setState({ entries: [] });
    vi.mocked(api.updateInstallOnQuit).mockClear();
    try {
      engine.session = "streaming";
      poke();
      await eventually(() => expect(api.updateInstallOnQuit).toHaveBeenCalledWith(null, "10.7.3"));
      vi.mocked(api.updateInstallOnQuit).mockClear();
      engine.session = "idle";
      poke();
      await eventually(() =>
        expect(api.updateInstallOnQuit).toHaveBeenCalledWith(download("10.7.3").path, "10.7.3"),
      );
    } finally {
      engine.session = "idle";
    }
  });

  it("leaves an update that needs a password (or by hand) to the person", async () => {
    const api = await import("../api/update");
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.3"));
    vi.mocked(api.updateCanSelfInstall).mockResolvedValue(false);
    const { useUpdateStore } = await import("./update");
    await useUpdateStore.getState().checkNow();
    await settle();
    expect(api.updateDownload).not.toHaveBeenCalled();
    expect(useUpdateStore.getState().phase.kind).toBe("available");
    expect(await titles()).toEqual(["update_available_button 10.7.3"]);
  });

  it("not with install on quit off", async () => {
    const api = await import("../api/update");
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.3"));
    localStorage.setItem("ps4upload.update.installOnQuit", "0");
    const { useUpdateStore } = await import("./update");
    await useUpdateStore.getState().checkNow();
    await settle();
    expect(api.updateCanSelfInstall).not.toHaveBeenCalled();
    expect(api.updateDownload).not.toHaveBeenCalled();
  });

  it("waits while something transfers", async () => {
    engine.transfers = [{ state: "running" }];
    const api = await import("../api/update");
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.3"));
    vi.mocked(api.updateDownload).mockResolvedValue(download("10.7.3"));
    const { useUpdateStore } = await import("./update");
    await useUpdateStore.getState().checkNow();
    await eventually(() => expect(api.updateCanSelfInstall).toHaveBeenCalled());
    await settle();
    // Asked, then waiting for the queue (it looks again every minute): nothing downloaded,
    // nothing said yet.
    expect(api.updateDownload).not.toHaveBeenCalled();
    expect(useUpdateStore.getState().phase.kind).toBe("available");
    expect(await titles()).toEqual([]);
  });

  it("a failed background download goes back to plain 'available'", async () => {
    const api = await import("../api/update");
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.3"));
    vi.mocked(api.updateDownload).mockRejectedValue(new Error("network down"));
    const { useUpdateStore } = await import("./update");
    await useUpdateStore.getState().checkNow();
    await eventually(async () =>
      expect(await titles()).toEqual(["update_available_button 10.7.3"]),
    );
    expect(useUpdateStore.getState().phase.kind).toBe("available");
  });

  it("a newer release the same day replaces the download without a second notice", async () => {
    const api = await import("../api/update");
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.2"));
    vi.mocked(api.updateDownload).mockResolvedValue(download("10.7.2"));
    const { useUpdateStore } = await import("./update");
    const downloadedVersion = () => {
      const p = useUpdateStore.getState().phase;
      return p.kind === "downloaded" ? p.result.latest_version : null;
    };
    await useUpdateStore.getState().checkNow();
    await eventually(async () =>
      expect(await titles()).toEqual(["update_notif_ready_title 10.7.2"]),
    );
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.3"));
    vi.mocked(api.updateDownload).mockResolvedValue(download("10.7.3"));
    await useUpdateStore.getState().checkNow();
    await eventually(() => expect(downloadedVersion()).toBe("10.7.3"));
    await settle();
    expect(await titles()).toEqual(["update_notif_ready_title 10.7.2"]);
    // A day later, the next one is said again.
    localStorage.setItem(
      "ps4upload.update.notified-at",
      String(Date.now() - 25 * 60 * 60 * 1000),
    );
    vi.mocked(api.updateCheck).mockResolvedValue(result("10.7.4"));
    vi.mocked(api.updateDownload).mockResolvedValue(download("10.7.4"));
    await useUpdateStore.getState().checkNow();
    await eventually(async () =>
      expect(await titles()).toEqual(["update_notif_ready_title 10.7.2", "update_notif_ready_title 10.7.4"]),
    );
  });
});

describe("closed to the tray", () => {
  beforeEach(() => {
    installStorage();
    vi.resetModules();
    vi.clearAllMocks();
    listeners.clear();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("hints once per version that an armed update waits for Quit", async () => {
    const { trayHintVersion, useUpdateStore } = await import("./update");
    const armed = {
      phase: {
        kind: "downloaded" as const,
        result: result("10.7.3"),
        download: download("10.7.3"),
      },
      installOnQuitArmed: true,
    };
    expect(trayHintVersion(armed, null)).toBe("10.7.3");
    expect(trayHintVersion(armed, "10.7.3")).toBeNull();
    expect(
      trayHintVersion({ ...armed, installOnQuitArmed: false }, null),
    ).toBeNull();
    expect(
      trayHintVersion(
        { phase: { kind: "idle" }, installOnQuitArmed: true },
        null,
      ),
    ).toBeNull();

    vi.useFakeTimers();
    await Promise.resolve();
    const closed = listeners.get("tray-closed");
    expect(closed).toBeDefined();
    useUpdateStore.setState(armed);
    closed!();
    await vi.advanceTimersByTimeAsync(600);
    closed!();
    await vi.advanceTimersByTimeAsync(600);
    expect(await titles()).toEqual(["update_tray_hint_title 10.7.3"]);
    // Nothing armed: nothing said.
    useUpdateStore.setState({
      ...armed,
      installOnQuitArmed: false,
      phase: { ...armed.phase, result: result("10.7.4") },
    });
    closed!();
    await vi.advanceTimersByTimeAsync(600);
    expect(await titles()).toHaveLength(1);
  });
});
