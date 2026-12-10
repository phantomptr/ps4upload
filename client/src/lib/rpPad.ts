// The PS4's controller (a DualShock 4) from the browser: the Gamepad API's standard layout, or the
// keyboard when no controller is connected. Pure functions, so the mapping is tested without a
// stream.

import type { MotionReading } from "./rpMotion";

/** Button bits, as the console numbers them. */
export const PadButton = {
  CROSS: 1,
  CIRCLE: 2,
  SQUARE: 4,
  TRIANGLE: 8,
  LEFT: 16,
  RIGHT: 32,
  UP: 64,
  DOWN: 128,
  L1: 256,
  R1: 512,
  L3: 1024,
  R3: 2048,
  OPTIONS: 4096,
  SHARE: 8192,
  TOUCHPAD: 16384,
  PS: 32768,
} as const;

/** One snapshot of the pad. Sticks are -32768..32767 (down and right positive); triggers 0-255. */
export interface PadState {
  buttons: number;
  l2: number;
  r2: number;
  lx: number;
  ly: number;
  rx: number;
  ry: number;
  /** One finger on the touchpad (x 0-1919, y 0-941), or none. */
  touch?: [number, number] | null;
  /** The controller's motion sensors (lib/rpMotion.ts), or none: held still and level. */
  motion?: MotionReading | null;
}

export const IDLE_PAD: PadState = { buttons: 0, l2: 0, r2: 0, lx: 0, ly: 0, rx: 0, ry: 0 };

/** A stick reading this close to the middle counts as the middle (worn sticks drift). The user
 *  can set it from 0 to MAX_STICK_DEADZONE (lib/rpControllerPrefs.ts). */
export const STICK_DEADZONE = 0.08;
export const MAX_STICK_DEADZONE = 0.3;

export function clampAxis(v: number): number {
  return Math.max(-32768, Math.min(32767, Math.round(v)));
}

/** The Gamepad API's standard layout, button index → pad bit. 6 and 7 are the analog triggers
 *  (read as L2/R2), 16 the PS button and 17 the touchpad click that browsers add for PlayStation
 *  controllers. */
export const STANDARD_BUTTON_BITS: readonly number[] = [
  PadButton.CROSS,
  PadButton.CIRCLE,
  PadButton.SQUARE,
  PadButton.TRIANGLE,
  PadButton.L1,
  PadButton.R1,
  0,
  0,
  PadButton.SHARE,
  PadButton.OPTIONS,
  PadButton.L3,
  PadButton.R3,
  PadButton.UP,
  PadButton.DOWN,
  PadButton.LEFT,
  PadButton.RIGHT,
  PadButton.PS,
  PadButton.TOUCHPAD,
];

/** What `padFromGamepads` reads of a controller (the Gamepad API's shape, narrowed for tests). */
export interface GamepadLike {
  connected: boolean;
  buttons: ReadonlyArray<{ pressed: boolean; value: number }>;
  axes: ReadonlyArray<number>;
}

/** A stick axis (-1..1) as the PS4 reads it: 0 inside the dead zone, and past it scaled so the
 *  full push still reaches the end (no jump at the dead zone's edge). */
export function stickAxis(v: number | undefined, deadzone: number = STICK_DEADZONE): number {
  const dz = Math.max(0, Math.min(MAX_STICK_DEADZONE, Number.isFinite(deadzone) ? deadzone : STICK_DEADZONE));
  if (v === undefined || !Number.isFinite(v) || Math.abs(v) <= dz) return 0;
  const mag = Math.min(1, (Math.abs(v) - dz) / (1 - dz));
  return clampAxis(Math.sign(v) * mag * 32767);
}

function trigger(b: { pressed: boolean; value: number } | undefined): number {
  if (!b) return 0;
  const v = b.value > 0 ? b.value : b.pressed ? 1 : 0;
  return Math.max(0, Math.min(255, Math.round(v * 255)));
}

/** The pad the connected controllers amount to (all of them merged: buttons add up, the stick
 *  pushed furthest wins). */
export function padFromGamepads(pads: ReadonlyArray<GamepadLike | null>, deadzone: number = STICK_DEADZONE): PadState {
  const p = { ...IDLE_PAD };
  const pick = (cur: number, v: number) => (Math.abs(v) > Math.abs(cur) ? v : cur);
  const axisOf = (v: number | undefined) => stickAxis(v, deadzone);
  for (const g of pads) {
    if (!g || !g.connected) continue;
    STANDARD_BUTTON_BITS.forEach((bit, i) => {
      const b = g.buttons[i];
      if (bit && b && (b.pressed || b.value > 0.5)) p.buttons |= bit;
    });
    p.l2 = Math.max(p.l2, trigger(g.buttons[6]));
    p.r2 = Math.max(p.r2, trigger(g.buttons[7]));
    p.lx = pick(p.lx, axisOf(g.axes[0]));
    p.ly = pick(p.ly, axisOf(g.axes[1]));
    p.rx = pick(p.rx, axisOf(g.axes[2]));
    p.ry = pick(p.ry, axisOf(g.axes[3]));
  }
  return p;
}

/** What a key does: a button, a stick direction, or a trigger. */
export type KeyAction =
  | { button: number }
  | { stick: "lx" | "ly" | "rx" | "ry"; dir: -1 | 1 }
  | { trigger: "l2" | "r2" };

/** The keyboard map (KeyboardEvent.code → action), used when no controller is connected. */
export const DEFAULT_KEYMAP: Record<string, KeyAction> = {
  ArrowUp: { button: PadButton.UP },
  ArrowDown: { button: PadButton.DOWN },
  ArrowLeft: { button: PadButton.LEFT },
  ArrowRight: { button: PadButton.RIGHT },
  Enter: { button: PadButton.CROSS },
  Space: { button: PadButton.CROSS },
  Backspace: { button: PadButton.CIRCLE },
  KeyQ: { button: PadButton.SQUARE },
  KeyE: { button: PadButton.TRIANGLE },
  KeyZ: { button: PadButton.L1 },
  KeyC: { button: PadButton.R1 },
  Digit1: { trigger: "l2" },
  Digit3: { trigger: "r2" },
  KeyF: { button: PadButton.L3 },
  KeyG: { button: PadButton.R3 },
  KeyO: { button: PadButton.OPTIONS },
  KeyP: { button: PadButton.SHARE },
  KeyH: { button: PadButton.PS },
  KeyT: { button: PadButton.TOUCHPAD },
  KeyW: { stick: "ly", dir: -1 },
  KeyS: { stick: "ly", dir: 1 },
  KeyA: { stick: "lx", dir: -1 },
  KeyD: { stick: "lx", dir: 1 },
  KeyI: { stick: "ry", dir: -1 },
  KeyK: { stick: "ry", dir: 1 },
  KeyJ: { stick: "rx", dir: -1 },
  KeyL: { stick: "rx", dir: 1 },
};

/** The keyboard help: the keys as printed on a keyboard, and the i18n key of what they do (or a
 *  controller symbol that needs no translation). */
export const KEY_HELP: ReadonlyArray<{ keys: string; what: string }> = [
  { keys: "W A S D", what: "rp_key_left_stick" },
  { keys: "I J K L", what: "rp_key_right_stick" },
  { keys: "↑ ↓ ← →", what: "rp_key_dpad" },
  { keys: "Enter / Space", what: "✕" },
  { keys: "Backspace", what: "○" },
  { keys: "Q", what: "□" },
  { keys: "E", what: "△" },
  { keys: "Z / C", what: "L1 / R1" },
  { keys: "1 / 3", what: "L2 / R2" },
  { keys: "F / G", what: "L3 / R3" },
  { keys: "O", what: "OPTIONS" },
  { keys: "P", what: "SHARE" },
  { keys: "H", what: "rp_key_ps" },
  { keys: "T", what: "rp_key_touchpad" },
];

/** The pad the held keys amount to. */
export function padFromKeys(held: Iterable<string>, keymap: Record<string, KeyAction> = DEFAULT_KEYMAP): PadState {
  const p = { ...IDLE_PAD };
  for (const code of held) {
    const a = keymap[code];
    if (!a) continue;
    if ("button" in a) p.buttons |= a.button;
    else if ("stick" in a) p[a.stick] = clampAxis(p[a.stick] + a.dir * 32767);
    else p[a.trigger] = 255;
  }
  return p;
}

/** Both inputs at once (a controller and the keyboard). */
export function mergePads(a: PadState, b: PadState): PadState {
  return {
    buttons: a.buttons | b.buttons,
    l2: Math.max(a.l2, b.l2),
    r2: Math.max(a.r2, b.r2),
    lx: clampAxis(a.lx + b.lx),
    ly: clampAxis(a.ly + b.ly),
    rx: clampAxis(a.rx + b.rx),
    ry: clampAxis(a.ry + b.ry),
    touch: a.touch ?? b.touch ?? null,
    motion: a.motion ?? b.motion ?? null,
  };
}

export function samePad(a: PadState, b: PadState): boolean {
  return (
    a.buttons === b.buttons &&
    a.l2 === b.l2 &&
    a.r2 === b.r2 &&
    a.lx === b.lx &&
    a.ly === b.ly &&
    a.rx === b.rx &&
    a.ry === b.ry &&
    (a.touch?.[0] ?? -1) === (b.touch?.[0] ?? -1) &&
    (a.touch?.[1] ?? -1) === (b.touch?.[1] ?? -1) &&
    (a.motion?.t ?? -1) === (b.motion?.t ?? -1)
  );
}

/** The binary pad state the engine reads (20 bytes): 'P', buttons (u32 LE), l2, r2, the sticks
 *  (i16 LE: lx, ly, rx, ry), touching (0/1), touch x and y (u16 LE). With the controller's
 *  motion, 28 more: gyro x, y, z (i32 LE, mrad/s), accelerometer x, y, z (i32 LE, thousandths
 *  of g) and the reading's time (u32 LE, µs). */
export const PAD_RECORD_LEN = 20;
export const PAD_RECORD_LEN_MOTION = 48;

export function encodePad(p: PadState): ArrayBuffer {
  const buf = new ArrayBuffer(p.motion ? PAD_RECORD_LEN_MOTION : PAD_RECORD_LEN);
  const v = new DataView(buf);
  v.setUint8(0, 0x50);
  v.setUint32(1, p.buttons >>> 0, true);
  v.setUint8(5, Math.max(0, Math.min(255, p.l2)));
  v.setUint8(6, Math.max(0, Math.min(255, p.r2)));
  v.setInt16(7, clampAxis(p.lx), true);
  v.setInt16(9, clampAxis(p.ly), true);
  v.setInt16(11, clampAxis(p.rx), true);
  v.setInt16(13, clampAxis(p.ry), true);
  if (p.touch) {
    v.setUint8(15, 1);
    v.setUint16(16, Math.max(0, Math.min(1919, p.touch[0])), true);
    v.setUint16(18, Math.max(0, Math.min(941, p.touch[1])), true);
  }
  if (p.motion) {
    const int = (n: number) => (Number.isFinite(n) ? Math.max(-2147483648, Math.min(2147483647, Math.round(n))) : 0);
    [...p.motion.gyro, ...p.motion.accel].forEach((n, i) => v.setInt32(20 + i * 4, int(n), true));
    v.setUint32(44, p.motion.t >>> 0, true);
  }
  return buf;
}
