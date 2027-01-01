// The controller's motion sensors (gyro and accelerometer) for Remote Play, so games with motion
// controls see the controller move instead of "held still and level". Two sources:
//
//   - a DualShock 4 (or DualSense) read by the browser with WebHID (Chrome, Edge): the Gamepad
//     API never gives motion, so the controller's own input reports are read once the person
//     picks it (a click), and again on later visits without asking;
//   - a phone's own sensors (DeviceMotionEvent), when the app runs on a phone or tablet.
//
// The reading goes to the engine with the pad (lib/rpPad.ts encodePad), which tracks the
// orientation and puts it in the PS4's state packet (ps4upload-rp rp_stream/orientation.rs).
// Not tried on a PS4 yet.

import { hasReading } from "./motion";
export interface MotionReading {
  /** mrad/s, in the controller's axes (x right, y up out of its face, z toward the player). */
  gyro: [number, number, number];
  /** thousandths of g, gravity included (a controller lying flat reads +1000 on y). */
  accel: [number, number, number];
  /** µs, any clock, wrapping at 2^32. */
  t: number;
}

const DEG = Math.PI / 180;
const G = 9.80665;
const milli = (v: number) => Math.round(v * 1000) || 0; // never -0

// ── A phone's sensors ──────────────────────────────────────────────────────────────────────

/** One DeviceMotionEvent's readings in the controller's axes. The phone held sideways with its
 *  screen toward you is a controller held in front of you. `angle`: the screen's rotation
 *  (screen.orientation.angle). `invertAccel`: iOS reports acceleration with the opposite sign. */
export function phoneToController(
  rate: { alpha: number | null; beta: number | null; gamma: number | null } | null,
  acc: { x: number | null; y: number | null; z: number | null } | null,
  angle: number,
  timeMs: number,
  invertAccel: boolean,
): MotionReading {
  const th = (((angle % 360) + 360) % 360) * DEG;
  const c = Math.round(Math.cos(th));
  const s = Math.round(Math.sin(th));
  const turn = (x: number, y: number, z: number): [number, number, number] => [x * c - y * s, x * s + y * c, z];
  const g = turn((rate?.beta ?? 0) * DEG, (rate?.gamma ?? 0) * DEG, (rate?.alpha ?? 0) * DEG);
  const sign = invertAccel ? -1 : 1;
  const a = turn(((acc?.x ?? 0) * sign) / G, ((acc?.y ?? 0) * sign) / G, ((acc?.z ?? 0) * sign) / G);
  return {
    gyro: [milli(g[0]), milli(g[1]), milli(g[2])],
    accel: [milli(a[0]), milli(a[1]), milli(a[2])],
    t: Math.round(timeMs * 1000) >>> 0,
  };
}

function isIOS(): boolean {
  if (typeof navigator === "undefined") return false;
  return /iPad|iPhone|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
}

/** This device is a phone or tablet whose own sensors can move the controller. */
export function phoneMotionAvailable(): boolean {
  return (
    typeof window !== "undefined" &&
    "DeviceMotionEvent" in window &&
    window.isSecureContext !== false &&
    !!window.matchMedia?.("(pointer: coarse)").matches
  );
}

type PermissionAsking = { requestPermission?: () => Promise<"granted" | "denied"> };

/** Ask for the phone's motion (iOS asks the person; call it from a tap). True when allowed. */
export async function askPhoneMotion(): Promise<boolean> {
  const ask = (window.DeviceMotionEvent as unknown as PermissionAsking | undefined)?.requestPermission;
  if (!ask) return true;
  try {
    return (await ask()) === "granted";
  } catch {
    return false;
  }
}

// ── A DualShock 4 or DualSense over WebHID ─────────────────────────────────────────────────

export const SONY_VID = 0x054c;
/** DualShock 4 (first and second model) and Sony's wireless adapter for it. */
export const DS4_PIDS = [0x05c4, 0x09cc, 0x0ba0] as const;
/** DualSense, DualSense Edge. */
export const DUALSENSE_PIDS = [0x0ce6, 0x0df2] as const;
export const MOTION_PIDS: readonly number[] = [...DS4_PIDS, ...DUALSENSE_PIDS];

/** The sensors' nominal scale (no per-controller calibration): 16.384 counts per °/s for the
 *  gyro (±2000 °/s) and 8192 counts per g for the accelerometer. */
const GYRO_COUNTS_PER_DEG = 16.384;
const ACCEL_COUNTS_PER_G = 8192;

/** The raw sensors in one input report, report id first, or null when the report has none.
 *  DualShock 4: USB 0x01 (64 bytes) and Bluetooth 0x11 (78) have the state 1 and 3 bytes in;
 *  the timestamp (u16, 16/3 µs a count) at state byte 9, the gyro at 12 and the accelerometer at
 *  18 (i16 LE x, y, z each). DualSense: USB 0x01 (64) and Bluetooth 0x31 (78), state 1 and 2 in;
 *  gyro at 15, accelerometer at 21, timestamp (u32, 1/3 µs a count) at 27. */
export function parseMotionReport(
  productId: number,
  b: Uint8Array,
): { gyro: [number, number, number]; accel: [number, number, number]; ticks: number; ds4: boolean } | null {
  const ds4 = (DS4_PIDS as readonly number[]).includes(productId);
  let o: number;
  if (ds4) {
    if (b[0] === 0x01 && b.length === 64) {
      // Sony's adapter with no pad paired says so at byte 31 bit 2.
      if (productId === 0x0ba0 && b[31] & 0x04) return null;
      o = 1;
    } else if (b[0] === 0x11 && b.length >= 78) o = 3;
    else return null;
  } else {
    if (b[0] === 0x01 && b.length >= 64) o = 1;
    else if (b[0] === 0x31 && b.length >= 78) o = 2;
    else return null;
  }
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const i16 = (at: number) => v.getInt16(o + at, true);
  const g = ds4 ? 12 : 15;
  const a = ds4 ? 18 : 21;
  return {
    gyro: [i16(g), i16(g + 2), i16(g + 4)],
    accel: [i16(a), i16(a + 2), i16(a + 4)],
    ticks: ds4 ? v.getUint16(o + 9, true) : v.getUint32(o + 27, true),
    ds4,
  };
}

/** Raw sensor counts in the reading the engine takes. */
export function rawToReading(gyro: readonly number[], accel: readonly number[], tUs: number): MotionReading {
  const rad = (c: number) => (c / GYRO_COUNTS_PER_DEG) * DEG;
  const g = (c: number) => c / ACCEL_COUNTS_PER_G;
  return {
    gyro: [milli(rad(gyro[0])), milli(rad(gyro[1])), milli(rad(gyro[2]))],
    accel: [milli(g(accel[0])), milli(g(accel[1])), milli(g(accel[2]))],
    t: Math.round(tUs) >>> 0,
  };
}

/** The controller's own clock in µs: its counter wraps (a DualShock 4's every ~0.35 s), so
 *  each step is added up. */
export class ReportClock {
  private last: number | null = null;
  private us = 0;
  constructor(
    private readonly wrap: number,
    private readonly usPerTick: number,
  ) {}
  next(ticks: number): number {
    if (this.last !== null) {
      let d = ticks - this.last;
      if (d < 0) d += this.wrap;
      this.us = (this.us + d * this.usPerTick) % 2 ** 32;
    }
    this.last = ticks;
    return this.us;
  }
}

interface HidInputReportEventLike extends Event {
  reportId: number;
  data: DataView;
}
interface HidDeviceLike extends EventTarget {
  opened: boolean;
  vendorId: number;
  productId: number;
  open(): Promise<void>;
}
interface HidLike {
  getDevices(): Promise<HidDeviceLike[]>;
  requestDevice(o: { filters: Array<{ vendorId: number; productId?: number }> }): Promise<HidDeviceLike[]>;
}

function hid(): HidLike | null {
  if (typeof navigator === "undefined") return null;
  return ((navigator as Navigator & { hid?: HidLike }).hid ?? null) as HidLike | null;
}

/** This browser can read a controller's motion itself (WebHID: Chrome, Edge). */
export function webHidMotionAvailable(): boolean {
  return !!hid();
}

let latest: MotionReading | null = null;
let latestAt = 0;
const watched = new WeakSet<HidDeviceLike>();
let hidDevices = 0;
/** A reading older than this is the controller gone quiet (unplugged, asleep): none then. */
export const MOTION_STALE_MS = 500;

const hasMotion = (d: HidDeviceLike) => d.vendorId === SONY_VID && MOTION_PIDS.includes(d.productId);

async function watch(d: HidDeviceLike): Promise<boolean> {
  if (watched.has(d)) return true;
  try {
    if (!d.opened) await d.open();
  } catch {
    return false;
  }
  watched.add(d);
  hidDevices++;
  const ds4 = (DS4_PIDS as readonly number[]).includes(d.productId);
  const clock = ds4 ? new ReportClock(0x10000, 16 / 3) : new ReportClock(2 ** 32, 1 / 3);
  d.addEventListener("inputreport", (ev) => {
    const e = ev as HidInputReportEventLike;
    const bytes = new Uint8Array(e.data.byteLength + 1);
    bytes[0] = e.reportId;
    bytes.set(new Uint8Array(e.data.buffer, e.data.byteOffset, e.data.byteLength), 1);
    const r = parseMotionReport(d.productId, bytes);
    if (!r) return;
    latest = rawToReading(r.gyro, r.accel, clock.next(r.ticks));
    latestAt = performance.now();
  });
  return true;
}

/** The controllers this site was already allowed to read: read them again (no prompt). */
export async function reopenMotionControllers(): Promise<boolean> {
  const h = hid();
  if (!h) return false;
  try {
    for (const d of await h.getDevices()) if (hasMotion(d)) await watch(d);
  } catch {
    // Not allowed here (a permissions policy, say).
  }
  return hidDevices > 0;
}

/** Ask the browser for the controller (call from a click). True when one is being read. */
export async function connectMotionController(): Promise<boolean> {
  const h = hid();
  if (!h) return false;
  try {
    const picked = await h.requestDevice({ filters: MOTION_PIDS.map((productId) => ({ vendorId: SONY_VID, productId })) });
    let ok = false;
    for (const d of picked) if (hasMotion(d) && (await watch(d))) ok = true;
    return ok;
  } catch {
    return false;
  }
}

/** A controller's motion is being read in this browser. */
export function motionControllerConnected(): boolean {
  return hidDevices > 0;
}

// ── The phone's sensors, on and off ────────────────────────────────────────────────────────

let phoneStop: (() => void) | null = null;

/** Read the phone's own sensors (on) or stop (off). */
export function setPhoneMotion(on: boolean): void {
  if (!on) {
    phoneStop?.();
    phoneStop = null;
    return;
  }
  if (phoneStop || typeof window === "undefined") return;
  const ios = isIOS();
  const handler = (e: DeviceMotionEvent) => {
    if (!hasReading(e)) return;
    const angle = typeof screen !== "undefined" && screen.orientation ? screen.orientation.angle : 0;
    latest = phoneToController(e.rotationRate, e.accelerationIncludingGravity, angle, e.timeStamp, ios);
    latestAt = performance.now();
  };
  window.addEventListener("devicemotion", handler);
  phoneStop = () => window.removeEventListener("devicemotion", handler);
}

/** The newest motion reading, or null when nothing has moved lately. */
export function currentMotion(now: number = performance.now()): MotionReading | null {
  return latest && now - latestAt < MOTION_STALE_MS ? latest : null;
}

/** Test hooks. */
export function setMotionForTest(m: MotionReading | null, at: number): void {
  latest = m;
  latestAt = at;
}
export function resetMotionForTest(): void {
  latest = null;
  latestAt = 0;
  hidDevices = 0;
  phoneStop?.();
  phoneStop = null;
}
