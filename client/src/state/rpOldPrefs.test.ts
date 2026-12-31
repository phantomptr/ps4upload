import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const saved = vi.hoisted(() => new Map<string, string>());
vi.mock("../lib/safeStorage", () => ({
  safeGetItem: (k: string) => saved.get(k) ?? null,
  safeSetItem: (k: string, v: string) => void saved.set(k, v),
  safeRemoveItem: (k: string) => void saved.delete(k),
}));

import { DEFAULT_PICTURE } from "../lib/rpPicture";
import { readOldRpPrefs } from "./rpOldPrefs";
import { loadRpPrefs } from "./remotePlay";

beforeEach(() => saved.clear());
afterEach(() => saved.clear());

describe("Play's settings from 0.0.12 and older", () => {
  it("are nothing when none were kept", () => {
    expect(readOldRpPrefs()).toEqual({});
  });

  it("become today's", () => {
    saved.set("ps4upload.rp.quality.v1", "1080_60");
    saved.set("ps4upload.rp.keepAlive.v1", "300");
    saved.set("ps4upload.rp.volume.v1", "0.4");
    saved.set("ps4upload.rp.replay.v1", "30");
    saved.set("ps4upload.rp.picture.v1", JSON.stringify({ fit: "fill", brightness: 120, contrast: 100, saturation: 0 }));
    saved.set(
      "ps4upload.rp.controller.v1",
      JSON.stringify({ deadzone: 0.2, buttonMap: { share: "touchpad" }, mouseTouchpad: true, touchSize: "l", touchOpacity: 0.5 }),
    );
    expect(loadRpPrefs()).toMatchObject({
      res: "1920x1080",
      fps: 60,
      keepAliveS: 300,
      volume: 0.4,
      replayS: 30,
      fit: "fill",
      picture: { brightness: 20, contrast: 0, saturation: -50 },
      deadzone: 0.2,
      buttonMap: { share: "touchpad" },
      mouseTouchpad: true,
      touchSize: "l",
      touchOpacity: 0.5,
    });
  });

  it("are left alone once today's were saved", () => {
    saved.set("ps4upload.rp.quality.v1", "1080_60");
    saved.set("ps4upload.rp_prefs.v1", JSON.stringify({ fps: 30 }));
    expect(loadRpPrefs()).toMatchObject({ res: "1280x720", fps: 30 });
  });

  it("keep the picture as it came for someone who had set anything, and a new install starts with Sharpest", () => {
    expect(loadRpPrefs().picture).toMatchObject({ enhance: "smart", auto: true });
    saved.set("ps4upload.rp.keepAlive.v1", "300");
    expect(loadRpPrefs().picture).toEqual(DEFAULT_PICTURE);
    saved.clear();
    // Saved by this version's settings, before there were picture tools or with them left off.
    saved.set("ps4upload.rp_prefs.v1", JSON.stringify({ fps: 30 }));
    expect(loadRpPrefs().picture).toEqual(DEFAULT_PICTURE);
    const { deband: _d, auto: _a, ...before } = DEFAULT_PICTURE;
    saved.set("ps4upload.rp_prefs.v1", JSON.stringify({ picture: before }));
    expect(loadRpPrefs().picture).toEqual(DEFAULT_PICTURE);
    saved.set("ps4upload.rp_prefs.v1", JSON.stringify({ picture: { ...before, enhance: "fsr", sharpen: 40, contrast: 5 } }));
    expect(loadRpPrefs().picture).toEqual({ ...DEFAULT_PICTURE, enhance: "fsr", sharpen: 40, contrast: 5 });
  });
});
