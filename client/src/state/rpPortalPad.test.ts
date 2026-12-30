import { afterEach, describe, expect, it, vi } from "vitest";
import * as storage from "../lib/safeStorage";
import { loadRpPrefs } from "./remotePlay";

const KEY = "ps4upload.rp_prefs.v1";
const PORTAL = "Mozilla/5.0 (Linux; Android 13; Bengal for arm64 Build/7.3.0-20261002.r1-rel; wv) Chrome/109.0.5414.123";
const PHONE = "Mozilla/5.0 (Linux; Android 16; Pixel 9 Build/BP2A.250605.031; wv) Chrome/140.0.0.0";

/** A device with this saved; `choose` is what Settings writes. */
function device(userAgent: string, saved: Record<string, object>) {
  const kept = new Map(Object.entries(saved).map(([k, v]) => [k, JSON.stringify(v)]));
  vi.stubGlobal("navigator", { userAgent });
  vi.spyOn(storage, "safeGetItem").mockImplementation((k) => kept.get(k) ?? null);
  vi.spyOn(storage, "safeSetItem").mockImplementation((k, v) => void kept.set(k, v));
  return { choose: (v: "on" | "off") => kept.set(KEY, JSON.stringify({ ...loadRpPrefs(), touchControls: v })) };
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("the on-screen controller an older version saved as on", () => {
  it("is dropped once on a PlayStation Portal, the other settings kept", () => {
    const portal = device(PORTAL, { [KEY]: { touchControls: "on", res: "1280x720" } });
    expect(loadRpPrefs()).toMatchObject({ touchControls: "auto", res: "1280x720" });
    portal.choose("on");
    expect(loadRpPrefs().touchControls).toBe("on");
    expect(loadRpPrefs().touchControls).toBe("on");
  });

  it("the same for one from 0.0.12 or older", () => {
    device(PORTAL, { "ps4upload.rp.controller.v1": { touchControls: "on" } });
    expect(loadRpPrefs().touchControls).toBe("auto");
    expect(loadRpPrefs().touchControls).toBe("auto");
  });

  it("keeps an off, and the first choice on a new install", () => {
    device(PORTAL, { [KEY]: { touchControls: "off" } });
    expect(loadRpPrefs().touchControls).toBe("off");
    const fresh = device(PORTAL, {});
    expect(loadRpPrefs().touchControls).toBe("auto");
    fresh.choose("on");
    expect(loadRpPrefs().touchControls).toBe("on");
  });

  it("stays on every other device", () => {
    device(PHONE, { [KEY]: { touchControls: "on" } });
    expect(loadRpPrefs().touchControls).toBe("on");
  });
});
