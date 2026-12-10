import { describe, expect, it, vi } from "vitest";

import {
  CONTROLLER_PREFS_KEY,
  DEFAULT_CONTROLLER_PREFS,
  loadControllerPrefs,
  readControllerPrefs,
  saveControllerPrefs,
} from "./rpControllerPrefs";
import { MAX_STICK_DEADZONE } from "./rpPad";
import { pictureArea, pressesPad, touchAt, TOUCH_H, TOUCH_W } from "./rpTouch";

describe("touch pad from the mouse", () => {
  const box = { left: 100, top: 50, width: 1600, height: 900 };

  it("maps the picture's corners onto the pad's", () => {
    expect(touchAt(100, 50, box, 1280, 720)).toEqual([0, 0]);
    expect(touchAt(1700, 950, box, 1280, 720)).toEqual([TOUCH_W - 1, TOUCH_H - 1]);
    expect(touchAt(900, 500, box, 1280, 720)).toEqual([960, 471]);
  });

  it("leaves out the bars around a picture of another shape", () => {
    // A 4:3 box shows a 16:9 picture with bars above and below.
    const tall = { left: 0, top: 0, width: 800, height: 600 };
    const a = pictureArea(tall, 1280, 720);
    expect(a.width).toBe(800);
    expect(a.height).toBe(450);
    expect(a.top).toBe(75);
    expect(touchAt(400, 40, tall, 1280, 720)).toBeNull();
    expect(touchAt(400, 75, tall, 1280, 720)).toEqual([960, 0]);
    expect(touchAt(-1, 300, tall, 1280, 720)).toBeNull();
  });

  it("presses the pad with the right or middle button only", () => {
    expect(pressesPad(1)).toBe(false);
    expect(pressesPad(2)).toBe(true);
    expect(pressesPad(4)).toBe(true);
    expect(pressesPad(0)).toBe(false);
  });
});

describe("controller settings", () => {
  it("checks what was stored", () => {
    expect(readControllerPrefs(null)).toEqual(DEFAULT_CONTROLLER_PREFS);
    expect(readControllerPrefs({ deadzone: 5, buttonMap: { cross: "circle", jump: "x" }, mouseTouchpad: true })).toEqual({
      deadzone: MAX_STICK_DEADZONE,
      buttonMap: { cross: "circle" },
      mouseTouchpad: true,
      mouseAim: false,
      mouseSensitivity: 1,
      motion: false,
      touchControls: "auto",
      touchSize: "m",
      touchOpacity: 1,
    });
    // The on-screen controller's settings stay in range.
    expect(readControllerPrefs({ touchControls: "on", touchSize: "l", touchOpacity: 0.1 })).toMatchObject({
      touchControls: "on",
      touchSize: "l",
      touchOpacity: 0.25,
    });
    expect(readControllerPrefs({ touchControls: "x", touchSize: 3, touchOpacity: "1" })).toMatchObject({
      touchControls: "auto",
      touchSize: "m",
      touchOpacity: 1,
    });
    // Motion is on only when stored as true.
    expect(readControllerPrefs({ motion: "yes" }).motion).toBe(false);
    expect(readControllerPrefs({ motion: true }).motion).toBe(true);
    // One mouse mode at a time; the speed stays in range.
    expect(readControllerPrefs({ mouseAim: true, mouseSensitivity: 9 })).toMatchObject({ mouseAim: true, mouseSensitivity: 3 });
    expect(readControllerPrefs({ mouseAim: true, mouseTouchpad: true }).mouseAim).toBe(false);
    expect(readControllerPrefs({ deadzone: -1 }).deadzone).toBe(0);
    expect(readControllerPrefs({ deadzone: "x" }).deadzone).toBe(DEFAULT_CONTROLLER_PREFS.deadzone);
  });

  it("keeps them between runs", () => {
    const store = new Map<string, string>();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => void store.set(k, v),
      },
    });
    try {
      expect(loadControllerPrefs()).toEqual(DEFAULT_CONTROLLER_PREFS);
      const saved = { deadzone: 0.15, buttonMap: { share: "touchpad" as const }, mouseTouchpad: true, mouseAim: false, mouseSensitivity: 1.5, motion: true, touchControls: "on" as const, touchSize: "s" as const, touchOpacity: 0.6 };
      saveControllerPrefs(saved);
      expect(loadControllerPrefs()).toEqual(saved);
      store.set(CONTROLLER_PREFS_KEY, "not json");
      expect(loadControllerPrefs()).toEqual(DEFAULT_CONTROLLER_PREFS);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
