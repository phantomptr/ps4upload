// The controller's state as the engine's Remote Play socket takes it: a binary record (engine
// rp_ws.rs), with the motion sensors after it when there is a reading.

import type { PadState } from "./remotePlayStream";

const clampAxis = (v: number) => Math.max(-32768, Math.min(32767, Math.round(v)));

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
