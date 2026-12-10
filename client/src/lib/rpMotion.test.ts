import { afterEach, describe, expect, it } from "vitest";
import {
  MOTION_STALE_MS,
  ReportClock,
  currentMotion,
  parseMotionReport,
  phoneToController,
  rawToReading,
  resetMotionForTest,
  setMotionForTest,
} from "./rpMotion";
import { PAD_RECORD_LEN, PAD_RECORD_LEN_MOTION, IDLE_PAD, encodePad, samePad } from "./rpPad";

function ds4Usb(gyro: number[], accel: number[], ticks: number): Uint8Array {
  const b = new Uint8Array(64);
  const v = new DataView(b.buffer);
  b[0] = 0x01;
  v.setUint16(1 + 9, ticks, true);
  gyro.forEach((g, i) => v.setInt16(1 + 12 + i * 2, g, true));
  accel.forEach((a, i) => v.setInt16(1 + 18 + i * 2, a, true));
  return b;
}

afterEach(() => resetMotionForTest());

describe("controller motion", () => {
  it("reads a DualShock 4's USB report", () => {
    const r = parseMotionReport(0x09cc, ds4Usb([164, -164, 0], [0, 8192, -8192], 300));
    expect(r).toEqual({ gyro: [164, -164, 0], accel: [0, 8192, -8192], ticks: 300, ds4: true });
  });

  it("reads a DualShock 4's Bluetooth report two bytes further in", () => {
    const b = new Uint8Array(78);
    const v = new DataView(b.buffer);
    b[0] = 0x11;
    v.setInt16(3 + 12, 1000, true);
    v.setInt16(3 + 20, 8192, true);
    expect(parseMotionReport(0x05c4, b)?.gyro[0]).toBe(1000);
    expect(parseMotionReport(0x05c4, b)?.accel[1]).toBe(8192);
  });

  it("reads a DualSense's USB report", () => {
    const b = new Uint8Array(64);
    const v = new DataView(b.buffer);
    b[0] = 0x01;
    v.setInt16(1 + 15, -50, true);
    v.setInt16(1 + 23, 8192, true);
    v.setUint32(1 + 27, 123456, true);
    expect(parseMotionReport(0x0ce6, b)).toEqual({ gyro: [-50, 0, 0], accel: [0, 8192, 0], ticks: 123456, ds4: false });
  });

  it("skips reports with no sensors and the adapter with no pad", () => {
    expect(parseMotionReport(0x09cc, new Uint8Array(10).fill(1))).toBeNull();
    const idle = ds4Usb([0, 0, 0], [0, 0, 0], 0);
    idle[31] = 0x04;
    expect(parseMotionReport(0x0ba0, idle)).toBeNull();
  });

  it("turns counts into mrad/s and thousandths of g", () => {
    // 16.384 counts per °/s: 164 counts ≈ 10 °/s ≈ 175 mrad/s. 8192 counts = 1 g.
    const m = rawToReading([164, 0, -164], [0, 8192, 4096], 42);
    expect(m.gyro[0]).toBeGreaterThan(170);
    expect(m.gyro[0]).toBeLessThan(180);
    expect(m.gyro[1]).toBe(0);
    expect(m.gyro[2]).toBe(-m.gyro[0]);
    expect(m.accel).toEqual([0, 1000, 500]);
    expect(m.t).toBe(42);
  });

  it("adds up a wrapping controller clock", () => {
    const c = new ReportClock(0x10000, 16 / 3);
    expect(c.next(0xfff0)).toBe(0);
    expect(c.next(0x0010)).toBeCloseTo((0x20 * 16) / 3);
  });

  it("turns a sideways phone into the controller's axes", () => {
    // Held sideways (90°), gravity along the phone's x reads as the controller's +y.
    const m = phoneToController({ alpha: 0, beta: 0, gamma: 0 }, { x: 9.80665, y: 0, z: 0 }, 90, 1, false);
    expect(m.accel).toEqual([0, 1000, 0]);
    expect(m.t).toBe(1000);
  });

  it("forgets a reading that went quiet", () => {
    const m = rawToReading([0, 0, 0], [0, 8192, 0], 1);
    setMotionForTest(m, 1000);
    expect(currentMotion(1000 + MOTION_STALE_MS - 1)).toEqual(m);
    expect(currentMotion(1000 + MOTION_STALE_MS + 1)).toBeNull();
  });

  it("sends the motion after the pad", () => {
    expect(encodePad(IDLE_PAD).byteLength).toBe(PAD_RECORD_LEN);
    const motion = { gyro: [1500, -2, 3] as [number, number, number], accel: [0, 1000, -7] as [number, number, number], t: 99 };
    const b = new DataView(encodePad({ ...IDLE_PAD, motion }));
    expect(b.byteLength).toBe(PAD_RECORD_LEN_MOTION);
    expect([20, 24, 28, 32, 36, 40].map((o) => b.getInt32(o, true))).toEqual([1500, -2, 3, 0, 1000, -7]);
    expect(b.getUint32(44, true)).toBe(99);
    // A new reading is a new pad, so it is sent.
    expect(samePad({ ...IDLE_PAD, motion }, { ...IDLE_PAD, motion: { ...motion, t: 100 } })).toBe(false);
  });
});
