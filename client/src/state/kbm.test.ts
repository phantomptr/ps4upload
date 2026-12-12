import { afterEach, describe, expect, it, vi } from "vitest";

import { installWindowStub } from "../test-utils/storage";
import { DEFAULT_SHORTCUTS, type Shortcut } from "../lib/kbmShortcuts";
import { SHORTCUTS_KEY, _reloadKbmStoreForTest, useKbmStore } from "./kbm";

const F8: Shortcut = { ctrl: false, alt: false, shift: false, meta: false, code: "F8" };

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the release shortcut, kept on this device", () => {
  it("starts at Ctrl+Option / Ctrl+Alt", () => {
    installWindowStub();
    _reloadKbmStoreForTest();
    expect(useKbmStore.getState().shortcuts).toEqual({ release: DEFAULT_SHORTCUTS.release });
  });

  it("keeps a changed key across a reload, and Reset puts the default back", () => {
    const storage = installWindowStub();
    _reloadKbmStoreForTest();
    useKbmStore.getState().setShortcut("release", F8);
    expect(JSON.parse(storage.getItem(SHORTCUTS_KEY) ?? "{}")).toEqual({ release: F8 });
    _reloadKbmStoreForTest();
    expect(useKbmStore.getState().shortcuts.release).toEqual(F8);
    useKbmStore.getState().setShortcut("release", null);
    expect(useKbmStore.getState().shortcuts.release).toEqual(DEFAULT_SHORTCUTS.release);
    _reloadKbmStoreForTest();
    expect(useKbmStore.getState().shortcuts.release).toEqual(DEFAULT_SHORTCUTS.release);
  });

  it("falls back to the default for a stored value that is not a shortcut", () => {
    installWindowStub({ [SHORTCUTS_KEY]: JSON.stringify({ release: { ctrl: true, code: null }, cycle: F8 }) });
    _reloadKbmStoreForTest();
    expect(useKbmStore.getState().shortcuts).toEqual({ release: DEFAULT_SHORTCUTS.release });
    installWindowStub({ [SHORTCUTS_KEY]: "not json" });
    _reloadKbmStoreForTest();
    expect(useKbmStore.getState().shortcuts.release).toEqual(DEFAULT_SHORTCUTS.release);
  });

  it("remembers that the first card was shown", () => {
    const storage = installWindowStub();
    _reloadKbmStoreForTest();
    expect(useKbmStore.getState().captureHinted).toBe(false);
    useKbmStore.getState().markCaptureHinted();
    expect(JSON.parse(storage.getItem("ps4upload.rp_kbm.v1") ?? "{}")).toEqual({ captureHinted: true });
    _reloadKbmStoreForTest();
    expect(useKbmStore.getState().captureHinted).toBe(true);
  });
});
