// The controller as Remote Play sends it: button bits, the keyboard's default keys, reading
// controllers through the Gamepad API (profiles, sticks at rest, deadzones) and rumble. Shared by
// the app's Remote Play screen (lib/rpStream.ts runs the stream), the guest page and the phone
// controller page.

import type { MotionReading } from "./motion";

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

export interface PadState {
  buttons: number;
  l2: number;
  r2: number;
  lx: number;
  ly: number;
  rx: number;
  ry: number;
  /** One finger on the touchpad, in its 1920×942 space, or none. */
  touch?: [number, number] | null;
  /** A phone's motion sensors in the controller's axes (lib/motion.ts), or none. */
  motion?: MotionReading | null;
  /** The buttons the game's turbo is pressing above 10 a second: the engine holds them about a
   *  frame instead of three (rp_stream/pad_pace.rs, lib/gameControls.ts). */
  turbo?: number;
}

export const IDLE_PAD: PadState = { buttons: 0, l2: 0, r2: 0, lx: 0, ly: 0, rx: 0, ry: 0 };

/** The touchpad point for a position on the picture (fractions 0-1 across and down). */
export function touchAt(fx: number, fy: number): [number, number] {
  const c = (v: number) => Math.max(0, Math.min(1, v));
  return [Math.round(c(fx) * 1919), Math.round(c(fy) * 941)];
}

/** What a key does: a button, a stick direction, or a trigger. */
export type KeyAction =
  | { button: number }
  | { stick: "lx" | "ly" | "rx" | "ry"; dir: -1 | 1 }
  | { trigger: "l2" | "r2" };

/** The default keyboard map (KeyboardEvent.code → action). */
export const DEFAULT_KEYMAP: Record<string, KeyAction> = {
  ArrowUp: { button: PadButton.UP },
  ArrowDown: { button: PadButton.DOWN },
  ArrowLeft: { button: PadButton.LEFT },
  ArrowRight: { button: PadButton.RIGHT },
  Enter: { button: PadButton.CROSS },
  Space: { button: PadButton.CROSS },
  Backspace: { button: PadButton.CIRCLE },
  Escape: { button: PadButton.CIRCLE },
  KeyQ: { button: PadButton.SQUARE },
  KeyE: { button: PadButton.TRIANGLE },
  KeyZ: { button: PadButton.L1 },
  KeyC: { button: PadButton.R1 },
  Digit1: { trigger: "l2" },
  Digit3: { trigger: "r2" },
  KeyF: { button: PadButton.L3 },
  KeyG: { button: PadButton.R3 },
  Tab: { button: PadButton.OPTIONS },
  Backquote: { button: PadButton.SHARE },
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

/** The actions a key can be set to, in the order the remap list shows them. */
export const PAD_ACTIONS: ReadonlyArray<{ id: string; label: string; action: KeyAction }> = [
  { id: "up", label: "D-pad up", action: { button: PadButton.UP } },
  { id: "down", label: "D-pad down", action: { button: PadButton.DOWN } },
  { id: "left", label: "D-pad left", action: { button: PadButton.LEFT } },
  { id: "right", label: "D-pad right", action: { button: PadButton.RIGHT } },
  { id: "cross", label: "✕", action: { button: PadButton.CROSS } },
  { id: "circle", label: "○", action: { button: PadButton.CIRCLE } },
  { id: "square", label: "□", action: { button: PadButton.SQUARE } },
  { id: "triangle", label: "△", action: { button: PadButton.TRIANGLE } },
  { id: "l1", label: "L1", action: { button: PadButton.L1 } },
  { id: "r1", label: "R1", action: { button: PadButton.R1 } },
  { id: "l2", label: "L2", action: { trigger: "l2" } },
  { id: "r2", label: "R2", action: { trigger: "r2" } },
  { id: "l3", label: "L3", action: { button: PadButton.L3 } },
  { id: "r3", label: "R3", action: { button: PadButton.R3 } },
  { id: "options", label: "Options", action: { button: PadButton.OPTIONS } },
  { id: "create", label: "SHARE button", action: { button: PadButton.SHARE } },
  { id: "ps", label: "PS button", action: { button: PadButton.PS } },
  { id: "touchpad", label: "Touchpad press", action: { button: PadButton.TOUCHPAD } },
  { id: "ls_up", label: "Left stick up", action: { stick: "ly", dir: -1 } },
  { id: "ls_down", label: "Left stick down", action: { stick: "ly", dir: 1 } },
  { id: "ls_left", label: "Left stick left", action: { stick: "lx", dir: -1 } },
  { id: "ls_right", label: "Left stick right", action: { stick: "lx", dir: 1 } },
  { id: "rs_up", label: "Right stick up", action: { stick: "ry", dir: -1 } },
  { id: "rs_down", label: "Right stick down", action: { stick: "ry", dir: 1 } },
  { id: "rs_left", label: "Right stick left", action: { stick: "rx", dir: -1 } },
  { id: "rs_right", label: "Right stick right", action: { stick: "rx", dir: 1 } },
];

const sameAction = (a: KeyAction, b: KeyAction) => JSON.stringify(a) === JSON.stringify(b);

/** The keys bound to an action. */
export function keysFor(keymap: Record<string, KeyAction>, action: KeyAction): string[] {
  return Object.entries(keymap)
    .filter(([, a]) => sameAction(a, action))
    .map(([k]) => k);
}

/** `keymap` with `code` as the one key for `action` (taken off whatever it did before). */
export function rebind(keymap: Record<string, KeyAction>, action: KeyAction, code: string): Record<string, KeyAction> {
  const next: Record<string, KeyAction> = {};
  for (const [k, a] of Object.entries(keymap)) {
    if (k !== code && !sameAction(a, action)) next[k] = a;
  }
  next[code] = action;
  return next;
}

const clampAxis = (v: number) => Math.max(-32768, Math.min(32767, Math.round(v)));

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

/** Gamepad API "standard" mapping, button index → pad bit (6/7 are the analog triggers; 17 is
 *  the touchpad click Chrome adds for PlayStation pads). */
export const STANDARD_BUTTON_BITS: readonly number[] = [
  PadButton.CROSS, PadButton.CIRCLE, PadButton.SQUARE, PadButton.TRIANGLE, PadButton.L1, PadButton.R1, 0, 0,
  PadButton.SHARE, PadButton.OPTIONS, PadButton.L3, PadButton.R3, PadButton.UP, PadButton.DOWN, PadButton.LEFT,
  PadButton.RIGHT, PadButton.PS, PadButton.TOUCHPAD,
];

/** Where one control of the console's pad comes from on a controller: a button (by index), or
 *  half of an axis (index, the direction it moves when pressed, and where it rests: -1 for a
 *  trigger reported as an axis that rests at one end). */
export type PadSource = { b: number } | { a: number; d: 1 | -1; rest?: number } | HatSource;

/** A d-pad reported as one axis (non-standard pads in Chromium and Firefox): 8 positions in
 *  sevenths from -1 (up) clockwise to 1 (up left), resting outside -1..1 (9/7). `at`: the position,
 *  0-7, this source means; its two neighbours (the diagonals) count too. */
export interface HatSource {
  h: number;
  at: number;
}

/** Up, right, down and left on a hat. */
export const HAT_UP = 0;
export const HAT_RIGHT = 2;
export const HAT_DOWN = 4;
export const HAT_LEFT = 6;

/** Where a hat axis's reading is, 0-7, or null at rest. */
export function hatPosition(v: number): number | null {
  if (!(Math.abs(v) <= 1.01)) return null;
  return Math.round((v + 1) * 3.5) % 8;
}

/** A stick axis: the controller's axis index, inverted when it reads the other way round. `hat`:
 *  the axis is a hat (a Joy-Con held sideways has its d-pad as the stick), read as its x or y. */
export interface PadAxis {
  a: number;
  inv?: boolean;
  hat?: "x" | "y";
}

const HAT_X = [0, 1, 1, 1, 0, -1, -1, -1];
const HAT_Y = [-1, -1, 0, 1, 1, 1, 0, -1];

/** A stick axis's reading on `g`, -1..1. */
export function axisValue(g: Gamepad, ax: PadAxis): number {
  const v = g.axes[ax.a] ?? 0;
  if (ax.hat) {
    const at = hatPosition(v);
    return at === null ? 0 : (ax.hat === "x" ? HAT_X : HAT_Y)[at];
  }
  return ax.inv ? -v : v;
}

/** How a controller's buttons and axes become the console's pad. Several sources may drive one
 *  button (an extra back button set to ✕ as well, say). */
export interface PadProfile {
  buttons: Array<[bit: number, src: PadSource]>;
  l2: PadSource | null;
  r2: PadSource | null;
  lx: PadAxis | null;
  ly: PadAxis | null;
  rx: PadAxis | null;
  ry: PadAxis | null;
}

/** The browser's "standard" layout (W3C Gamepad standard mapping). */
export const STANDARD_PROFILE: PadProfile = {
  buttons: STANDARD_BUTTON_BITS.flatMap((bit, i): Array<[number, PadSource]> => (bit ? [[bit, { b: i }]] : [])),
  l2: { b: 6 },
  r2: { b: 7 },
  lx: { a: 0 },
  ly: { a: 1 },
  rx: { a: 2 },
  ry: { a: 3 },
};

/** How far (0-1) a source is pressed on `g`. `analog`: read for a trigger, where a button's
 *  value is how far it is pulled. Browsers set `pressed` on an analog trigger from about a tenth
 *  of the way (Chromium at 30/255), so taken as all the way it made every pull a full one; a
 *  button that says pressed with no value (a digital one some browsers report so) is all the way. */
export function sourceValue(g: Gamepad, src: PadSource, analog = false): number {
  if ("b" in src) {
    const b = g.buttons[src.b];
    if (!b) return 0;
    if (analog && b.value > 0) return Math.min(1, b.value);
    return Math.max(b.pressed ? 1 : 0, b.value);
  }
  if ("h" in src) {
    const at = hatPosition(g.axes[src.h] ?? 9);
    if (at === null) return 0;
    const off = (at - src.at + 8) % 8;
    return off === 0 || off === 1 || off === 7 ? 1 : 0;
  }
  const v = g.axes[src.a];
  if (v === undefined) return 0;
  const rest = src.rest ?? 0;
  return Math.min(1, Math.max(0, (v - rest) / (src.d - rest)));
}

/** A controller the browser lays out the standard way, or one it does not recognize: then the
 *  standard order is the best guess (most controllers follow it), until it is mapped. A guess is
 *  known as one ([`isGuessedProfile`]): its right stick is checked for an axis that is no stick
 *  ([`stickAxisAtRest`]). */
export function guessProfile(g: Gamepad): PadProfile {
  if (g.mapping === "standard") return STANDARD_PROFILE;
  const known = hatGuesses.get(g.id);
  if (known) return known;
  // Only a hat at rest reads outside -1..1: one seen once is that pad's for this run.
  const hat = g.axes.findIndex((v) => Math.abs(v) > 1.05);
  if (hat < 0) return GUESSED_PROFILE;
  const prof: PadProfile = {
    ...STANDARD_PROFILE,
    buttons: [
      ...STANDARD_PROFILE.buttons,
      [PadButton.UP, { h: hat, at: HAT_UP }],
      [PadButton.RIGHT, { h: hat, at: HAT_RIGHT }],
      [PadButton.DOWN, { h: hat, at: HAT_DOWN }],
      [PadButton.LEFT, { h: hat, at: HAT_LEFT }],
    ],
  };
  guessed.add(prof);
  hatGuesses.set(g.id, prof);
  return prof;
}

/** The standard order as a guess, for a controller the browser did not lay out. */
const GUESSED_PROFILE: PadProfile = { ...STANDARD_PROFILE };

/** The profiles that are guesses. Kept beside them, not in them: a mapping saved from one is the
 *  player's own and no guess. */
const guessed = new WeakSet<PadProfile>([GUESSED_PROFILE]);

/** `prof` is the standard order taken as a guess, not a layout anything vouches for. */
export function isGuessedProfile(prof: PadProfile): boolean {
  return guessed.has(prof);
}

/** The usual layout plus a hat d-pad, per controller seen with one. */
const hatGuesses = new Map<string, PadProfile>();

/** An axis this far out is at its end. */
const AXIS_END = 0.98;
/** Held at an end this long without ever having come back to the middle: it rests there. */
export const AXIS_END_REST_MS = 2000;
/** Within this of the middle, for this long, after moving: a stick let go. */
const AXIS_MIDDLE = 0.3;
export const AXIS_MIDDLE_MS = 300;
/** Not read for this long (the stream was not on show): what it was doing before does not count. */
const AXIS_READ_GAP_MS = 500;

interface AxisRest {
  /** When it was last read. */
  seenAt: number;
  /** Since when it has been at an end without a break. */
  endAt: number | null;
  /** Since when it has been in the middle, after moving. */
  middleAt: number | null;
  moved: boolean;
  /** It came back to the middle by itself: a stick, for as long as it is connected. */
  stick: boolean;
  /** It rests at an end: read as centered. */
  rests: boolean;
}

/** What is known of each guessed axis, by controller (index and id) and axis. */
const axisRests = new Map<string, AxisRest>();

const restKey = (g: Gamepad, a: number) => `${g.index}|${g.id}|${a}`;

/**
 * An axis of a guessed layout that is taken for a stick: `v` while it behaves like one, 0 once it
 * shows it rests at an end. A stick rests in the middle; an analog trigger reported as an axis
 * rests at -1 (or 1). Guessed in the standard order, a controller whose third or fourth axis is a
 * trigger (or some other device the browser lists as a controller, with an axis parked at an end)
 * would hold the right stick all the way over for good: the camera turns and never stops, and
 * with several controllers the one pushed furthest wins, so the real one cannot stop it. So an
 * axis that stays at an end for [`AXIS_END_REST_MS`] before it has ever come back to the middle
 * and stayed is read as centered, until it does come back to the middle and stay (a stick let
 * go). One that has done that once is a stick from then on, however long it is held over.
 */
export function stickAxisAtRest(g: Gamepad, a: number, v: number, now: number): number {
  const key = restKey(g, a);
  let s = axisRests.get(key);
  if (!s) {
    s = { seenAt: now, endAt: null, middleAt: null, moved: false, stick: false, rests: false };
    axisRests.set(key, s);
  }
  if (now - s.seenAt > AXIS_READ_GAP_MS) {
    s.endAt = null;
    s.middleAt = null;
  }
  s.seenAt = now;
  const mag = Math.abs(v);
  if (mag >= AXIS_END) {
    s.moved = true;
    s.middleAt = null;
    if (!s.stick) {
      s.endAt ??= now;
      if (now - s.endAt >= AXIS_END_REST_MS) s.rests = true;
    }
  } else {
    s.endAt = null;
    if (mag >= AXIS_MIDDLE) {
      s.moved = true;
      s.middleAt = null;
    } else if (s.moved) {
      s.middleAt ??= now;
      if (now - s.middleAt >= AXIS_MIDDLE_MS) {
        // Out of a rest at an end it gets another look; otherwise it has shown it is a stick.
        if (s.rests) s.rests = false;
        else s.stick = true;
        s.moved = false;
        s.middleAt = null;
      }
    }
  }
  return s.rests ? 0 : v;
}

/** A stick axis has moved once its readings are this far apart (about the usual dead zone: a
 *  resting axis's jitter is far smaller, and a stick pushed at all goes past it at once). */
const AXIS_MOVED = 0.1;

interface AxisSpan {
  min: number;
  max: number;
  moved: boolean;
  /** Left out of the last read while at an end (several controllers, never moved). */
  heldBack: boolean;
}

/** The readings each stick axis has given since its controller was first read, by controller
 *  (index and id) and axis. */
const axisSpans = new Map<string, AxisSpan>();

/**
 * Whether stick axis `a` of `g` has moved since the controller was first read. With several
 * controllers the stick pushed furthest wins, so one axis that sits still away from the middle
 * (a wheel's pedal or a throttle at its end, a flight stick's lever, a virtual controller's
 * axis) held the stick over for good and the controller in the player's hands could not bring it
 * back. Such an axis has never moved; a stick in use has, from its first push. So while several
 * controllers are read, an axis counts only once it has moved (`several`), in any layout and for
 * both sticks. One controller alone is read as it always was.
 */
function stickAxisMoved(g: Gamepad, a: number, several: boolean): boolean {
  const v = g.axes[a];
  if (v === undefined || !Number.isFinite(v)) return true;
  const key = restKey(g, a);
  let s = axisSpans.get(key);
  if (!s) {
    s = { min: v, max: v, moved: false, heldBack: false };
    axisSpans.set(key, s);
  }
  if (!s.moved) {
    s.min = Math.min(s.min, v);
    s.max = Math.max(s.max, v);
    s.moved = s.max - s.min > AXIS_MOVED;
  }
  s.heldBack = several && !s.moved && Math.abs(v) >= AXIS_END;
  return s.moved;
}

/** The axes of `g` read as centered for resting at an end (see [`stickAxisAtRest`] and
 *  [`stickAxisMoved`]). */
export function axesAtRestEnd(g: Gamepad): number[] {
  const out: number[] = [];
  for (let a = 0; a < (g.axes?.length ?? 0); a++) {
    const key = restKey(g, a);
    if (axisRests.get(key)?.rests || axisSpans.get(key)?.heldBack) out.push(a);
  }
  return out;
}

/** For tests: forget what every axis showed. */
export function resetAxisRests(): void {
  axisRests.clear();
  axisSpans.clear();
}

/** A controller's own stick dead zones, 0-1 of the way out (0: the usual small one). For a worn
 *  stick that drifts: one resting at 80% plays as centered with 0.85. */
export interface StickDeadzones {
  left: number;
  right: number;
}

/** The largest dead zone kept: past it, a stick could not reach anything but full. */
export const MAX_STICK_DEADZONE = 0.95;

/** The usual dead zone, on each axis: a controller's own zone is never smaller. */
export const USUAL_STICK_DEADZONE = 0.08;

/** A stick through a round dead zone `dz` (0-1): inside it reads centered; outside, the rest of
 *  the way is stretched back in the same direction, so the edge is still all the way and a small
 *  push past the zone is a small move, not a jump. Not clamped: a square gate's corner or a hat's
 *  diagonal goes past 1 and is clamped on each axis by the caller, so it stays full on both. */
export function stickDeadzone(x: number, y: number, dz: number): [number, number] {
  const mag = Math.hypot(x, y);
  if (!(dz > 0)) return [x, y];
  if (mag <= dz) return [0, 0];
  const k = (mag - dz) / (1 - dz) / mag;
  return [x * k, y * k];
}

/** The pad the connected controllers amount to (all of them, merged), each read through its
 *  profile, and its own stick dead zones when it has them. */
export function padFromGamepads(
  pads: ReadonlyArray<Gamepad | null>,
  profileOf: (g: Gamepad) => PadProfile = guessProfile,
  deadzonesOf: (g: Gamepad) => StickDeadzones | null = () => null,
  now: number = globalThis.performance?.now?.() ?? Date.now(),
): PadState {
  const p = { ...IDLE_PAD };
  const axis = (v: number) => (Math.abs(v) < USUAL_STICK_DEADZONE ? 0 : clampAxis(v * 32767));
  // Several pads: the stick pushed furthest wins, so a resting pad does not cancel another.
  const pick = (cur: number, v: number) => (Math.abs(v) > Math.abs(cur) ? v : cur);
  // And an axis of theirs that has never moved is not a stick in use (stickAxisMoved).
  const several = pads.reduce((n, g) => n + (g?.connected ? 1 : 0), 0) > 1;
  // `checked`: a guessed layout's right stick, whose axes may be no stick at all (stickAxisAtRest).
  const read = (g: Gamepad, ax: PadAxis | null, checked: boolean) => {
    if (!ax) return 0;
    const raw = axisValue(g, ax);
    const v = checked && !ax.hat ? stickAxisAtRest(g, ax.a, raw, now) : raw;
    return !ax.hat && !stickAxisMoved(g, ax.a, several) && several ? 0 : v;
  };
  const stick = (g: Gamepad, ax: PadAxis | null, ay: PadAxis | null, dz: number, checked = false): [number, number] => {
    const x = read(g, ax, checked);
    const y = read(g, ay, checked);
    if (!(dz > 0)) return [axis(x), axis(y)];
    const [dx, dy] = stickDeadzone(x, y, Math.min(Math.max(dz, USUAL_STICK_DEADZONE), MAX_STICK_DEADZONE));
    return [clampAxis(dx * 32767), clampAxis(dy * 32767)];
  };
  for (const g of pads) {
    if (!g || !g.connected) continue;
    const prof = profileOf(g);
    const dz = deadzonesOf(g);
    for (const [bit, src] of prof.buttons) if (sourceValue(g, src) > 0.5) p.buttons |= bit;
    if (prof.l2) p.l2 = Math.max(p.l2, Math.round(sourceValue(g, prof.l2, true) * 255));
    if (prof.r2) p.r2 = Math.max(p.r2, Math.round(sourceValue(g, prof.r2, true) * 255));
    const [lx, ly] = stick(g, prof.lx, prof.ly, dz?.left ?? 0);
    const [rx, ry] = stick(g, prof.rx, prof.ry, dz?.right ?? 0, isGuessedProfile(prof));
    p.lx = pick(p.lx, lx);
    p.ly = pick(p.ly, ly);
    p.rx = pick(p.rx, rx);
    p.ry = pick(p.ry, ry);
  }
  return p;
}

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

/** Play the console's rumble on every controller that can (Gamepad API "dual-rumble").
 *  Each message is the current level, so it is played for a while and replaced by the next;
 *  zero stops it. */
export function playRumble(
  pads: ReadonlyArray<Gamepad | null>,
  strong: number,
  weak: number,
  /** The browser's own list: the app's controller readers (lib/nativePad.ts) have no motors, and
   *  the browser may see the same controller and be able to shake it. */
  browserPads: () => ReadonlyArray<Gamepad | null> = () => globalThis.navigator?.getGamepads?.() ?? [],
): number {
  let played = 0;
  for (const g of pads.some(vibrationActuator) ? pads : browserPads()) {
    const act = vibrationActuator(g);
    if (!act) continue;
    played++;
    if (strong === 0 && weak === 0) {
      void act.reset?.();
      continue;
    }
    void act.playEffect?.("dual-rumble", {
      duration: 1000,
      strongMagnitude: strong / 255,
      weakMagnitude: weak / 255,
    });
  }
  return played;
}

/** A pad's vibration actuator, if the browser gives it one. */
function vibrationActuator(g: Gamepad | null): GamepadHapticActuator | null | undefined {
  return (g as (Gamepad & { vibrationActuator?: GamepadHapticActuator | null }) | null)?.vibrationActuator;
}
