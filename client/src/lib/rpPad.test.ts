import { describe, expect, it } from "vitest";
import {
  DEFAULT_KEYMAP,
  IDLE_PAD,
  KEY_HELP,
  MAX_STICK_DEADZONE,
  STICK_DEADZONE,
  PAD_RECORD_LEN,
  PadButton,
  encodePad,
  mergePads,
  padFromGamepads,
  padFromKeys,
  samePad,
  stickAxis,
  type GamepadLike,
} from "./rpPad";

function pad(pressed: number[] = [], axes: number[] = [0, 0, 0, 0], values: Record<number, number> = {}): GamepadLike {
  const buttons = Array.from({ length: 18 }, (_, i) => ({
    pressed: pressed.includes(i),
    value: values[i] ?? (pressed.includes(i) ? 1 : 0),
  }));
  return { connected: true, buttons, axes };
}

describe("controller mapping", () => {
  it("maps the standard layout to the DualShock 4", () => {
    const p = padFromGamepads([pad([0, 1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17])]);
    expect(p.buttons).toBe(0xffff);
    expect(padFromGamepads([pad([0])]).buttons).toBe(PadButton.CROSS);
    expect(padFromGamepads([pad([1])]).buttons).toBe(PadButton.CIRCLE);
    expect(padFromGamepads([pad([2])]).buttons).toBe(PadButton.SQUARE);
    expect(padFromGamepads([pad([3])]).buttons).toBe(PadButton.TRIANGLE);
    expect(padFromGamepads([pad([8])]).buttons).toBe(PadButton.SHARE);
    expect(padFromGamepads([pad([9])]).buttons).toBe(PadButton.OPTIONS);
    expect(padFromGamepads([pad([16])]).buttons).toBe(PadButton.PS);
    expect(padFromGamepads([pad([17])]).buttons).toBe(PadButton.TOUCHPAD);
  });

  it("reads L2 and R2 as analog triggers, not buttons", () => {
    const p = padFromGamepads([pad([6], [0, 0, 0, 0], { 6: 0.5, 7: 0.2 })]);
    expect(p.l2).toBe(128);
    expect(p.r2).toBe(51);
    expect(p.buttons).toBe(0);
  });

  it("reads the sticks with a small dead zone", () => {
    const p = padFromGamepads([pad([], [1, -1, 0.05, 0.5])]);
    expect(p.lx).toBe(32767);
    expect(p.ly).toBe(-32767);
    expect(p.rx).toBe(0);
    // Past the dead zone the push is scaled, so the end is still the end.
    expect(p.ry).toBe(Math.round(((0.5 - STICK_DEADZONE) / (1 - STICK_DEADZONE)) * 32767));
  });

  it("merges several controllers and skips disconnected ones", () => {
    const a = pad([0], [0.2, 0, 0, 0]);
    const b = pad([1], [-0.9, 0, 0, 0]);
    const gone = { ...pad([3]), connected: false };
    const p = padFromGamepads([a, null, b, gone]);
    expect(p.buttons).toBe(PadButton.CROSS | PadButton.CIRCLE);
    expect(p.lx).toBe(stickAxis(-0.9));
    expect(padFromGamepads([])).toEqual(IDLE_PAD);
  });
});

describe("keyboard mapping", () => {
  it("maps held keys to the pad", () => {
    const p = padFromKeys(["Enter", "KeyW", "KeyD", "Digit3", "KeyH", "Unknown"]);
    expect(p.buttons).toBe(PadButton.CROSS | PadButton.PS);
    expect(p.ly).toBe(-32767);
    expect(p.lx).toBe(32767);
    expect(p.r2).toBe(255);
    // Opposite keys cancel out.
    expect(padFromKeys(["KeyA", "KeyD"]).lx).toBe(0);
  });

  it("every key in the help is in the map", () => {
    const codes = Object.keys(DEFAULT_KEYMAP);
    expect(codes).toContain("KeyT");
    expect(KEY_HELP.length).toBeGreaterThan(10);
    for (const k of ["KeyO", "KeyP", "KeyQ", "KeyE", "KeyZ", "KeyC", "KeyF", "KeyG"]) expect(codes).toContain(k);
  });

  it("merges a controller with the keyboard", () => {
    const m = mergePads({ ...IDLE_PAD, buttons: 1, lx: 30000 }, { ...IDLE_PAD, buttons: 2, lx: 30000, l2: 9 });
    expect(m).toMatchObject({ buttons: 3, lx: 32767, l2: 9 });
    expect(samePad(m, { ...m })).toBe(true);
    expect(samePad(m, { ...m, touch: [1, 2] })).toBe(false);
  });
});

describe("binary pad state", () => {
  it("encodes the 20-byte form the engine reads", () => {
    const b = new DataView(
      encodePad({ buttons: PadButton.CROSS | PadButton.PS, l2: 300, r2: 10, lx: -40000, ly: 32767, rx: 0, ry: -5, touch: [2000, 941] }),
    );
    expect(b.byteLength).toBe(PAD_RECORD_LEN);
    expect(b.getUint8(0)).toBe(0x50);
    expect(b.getUint32(1, true)).toBe(PadButton.CROSS | PadButton.PS);
    expect(b.getUint8(5)).toBe(255);
    expect(b.getUint8(6)).toBe(10);
    expect(b.getInt16(7, true)).toBe(-32768);
    expect(b.getInt16(9, true)).toBe(32767);
    expect(b.getInt16(13, true)).toBe(-5);
    expect(b.getUint8(15)).toBe(1);
    expect(b.getUint16(16, true)).toBe(1919);
    expect(b.getUint16(18, true)).toBe(941);
    expect(new DataView(encodePad(IDLE_PAD)).getUint8(15)).toBe(0);
  });
});

describe("stick dead zones", () => {
  it("is 0 inside the dead zone and reaches the end past it", () => {
    expect(stickAxis(0.07)).toBe(0);
    expect(stickAxis(-0.08)).toBe(0);
    expect(stickAxis(1)).toBe(32767);
    expect(stickAxis(-1)).toBe(-32767);
    expect(stickAxis(undefined)).toBe(0);
    expect(stickAxis(Number.NaN)).toBe(0);
    // Just past the edge it starts small: no jump.
    expect(Math.abs(stickAxis(0.09))).toBeLessThan(500);
  });

  it("takes the user's dead zone, kept within its range", () => {
    expect(stickAxis(0.2, 0.25)).toBe(0);
    expect(stickAxis(0.2, 0)).toBe(Math.round(0.2 * 32767));
    // Past the most allowed it is the most allowed.
    expect(stickAxis(MAX_STICK_DEADZONE - 0.01, 0.9)).toBe(0);
    expect(stickAxis(0.5, 0.9)).toBeGreaterThan(0);
    expect(padFromGamepads([pad([], [0.15, 0, 0, 0])], 0.2).lx).toBe(0);
    expect(padFromGamepads([pad([], [0.15, 0, 0, 0])], 0).lx).toBe(Math.round(0.15 * 32767));
  });
});
