// The Remote Play controller settings this computer keeps: the sticks' dead zone, which PS4
// button each controller button sends (lib/rpButtonMap.ts), and whether the mouse on the picture
// works the touch pad (lib/rpTouch.ts). Small and rebuildable, so in localStorage.

import { readButtonMap, type ButtonMap } from "./rpButtonMap";
import { MAX_STICK_DEADZONE, STICK_DEADZONE } from "./rpPad";
import { safeGetItem, safeSetItem } from "./safeStorage";

export const CONTROLLER_PREFS_KEY = "ps4upload.rp.controller.v1";

export interface ControllerPrefs {
  /** 0 to MAX_STICK_DEADZONE: a stick this close to the middle counts as the middle. */
  deadzone: number;
  buttonMap: ButtonMap;
  /** The mouse (or a trackpad) on the picture works the PS4's touch pad. */
  mouseTouchpad: boolean;
  /** The mouse aims: locked to the picture, it moves the right stick; clicks are R2 / L2. */
  mouseAim: boolean;
  /** How far a mouse move turns, 0.2 to 3. */
  mouseSensitivity: number;
  /** The controller's motion sensors (a DualShock 4 this browser reads, or a phone's own) go
   *  to the PS4 (lib/rpMotion.ts). */
  motion: boolean;
}

export const DEFAULT_CONTROLLER_PREFS: ControllerPrefs = {
  deadzone: STICK_DEADZONE,
  buttonMap: {},
  mouseTouchpad: false,
  mouseAim: false,
  mouseSensitivity: 1,
  motion: false,
};

/** Stored settings, checked: anything unknown or out of range falls back to the default. */
export function readControllerPrefs(v: unknown): ControllerPrefs {
  if (!v || typeof v !== "object" || Array.isArray(v)) return DEFAULT_CONTROLLER_PREFS;
  const o = v as Record<string, unknown>;
  const dz =
    typeof o.deadzone === "number" && Number.isFinite(o.deadzone)
      ? Math.max(0, Math.min(MAX_STICK_DEADZONE, o.deadzone))
      : STICK_DEADZONE;
  return {
    deadzone: Math.round(dz * 100) / 100,
    buttonMap: readButtonMap(o.buttonMap),
    mouseTouchpad: o.mouseTouchpad === true,
    // One mouse mode at a time: the touch pad wins when both were saved.
    mouseAim: o.mouseAim === true && o.mouseTouchpad !== true,
    mouseSensitivity:
      typeof o.mouseSensitivity === "number" && Number.isFinite(o.mouseSensitivity)
        ? Math.min(3, Math.max(0.2, Math.round(o.mouseSensitivity * 10) / 10))
        : 1,
    motion: o.motion === true,
  };
}

export function loadControllerPrefs(): ControllerPrefs {
  const raw = safeGetItem(CONTROLLER_PREFS_KEY);
  if (!raw) return DEFAULT_CONTROLLER_PREFS;
  try {
    return readControllerPrefs(JSON.parse(raw));
  } catch {
    return DEFAULT_CONTROLLER_PREFS;
  }
}

export function saveControllerPrefs(p: ControllerPrefs): void {
  safeSetItem(CONTROLLER_PREFS_KEY, JSON.stringify(readControllerPrefs(p)));
}
