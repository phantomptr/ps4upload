import { describe, expect, it } from "vitest";
import {
  KIND_AUDIO,
  KIND_VIDEO,
  avcCodecString,
  isKeyframe,
  parseAudioHeader,
  parseRecord,
  parseServerText,
  withHeader,
} from "./rpFrames";

function record(kind: number, flags: number, hi: number, lo: number, payload: number[]): Uint8Array {
  const b = new Uint8Array(10 + payload.length);
  const v = new DataView(b.buffer);
  b[0] = kind;
  b[1] = flags;
  v.setUint32(2, hi, false);
  v.setUint32(6, lo, false);
  b.set(payload, 10);
  return b;
}

describe("binary records", () => {
  it("reads kind, keyframe flag, time and payload", () => {
    const r = parseRecord(record(KIND_VIDEO, 1, 1, 5, [0, 0, 1, 0x65]).buffer as ArrayBuffer);
    expect(r).not.toBeNull();
    expect(r!.kind).toBe(KIND_VIDEO);
    expect(r!.keyframe).toBe(true);
    expect(r!.micros).toBe(2 ** 32 + 5);
    expect(Array.from(r!.payload)).toEqual([0, 0, 1, 0x65]);
  });

  it("reads a record inside a bigger buffer, and refuses a short one", () => {
    const whole = new Uint8Array(20);
    whole.set(record(KIND_AUDIO, 0, 0, 7, [1, 2]), 4);
    const r = parseRecord(whole.subarray(4, 16));
    expect(r?.kind).toBe(KIND_AUDIO);
    expect(r?.keyframe).toBe(false);
    expect(r?.micros).toBe(7);
    expect(Array.from(r!.payload)).toEqual([1, 2]);
    expect(parseRecord(new Uint8Array(9))).toBeNull();
  });
});

describe("H.264", () => {
  it("names the codec from the SPS", () => {
    expect(avcCodecString(new Uint8Array([0, 0, 0, 1, 0x67, 0x4d, 0x40, 0x28, 0xff]))).toBe("avc1.4d4028");
    expect(avcCodecString(new Uint8Array([0, 0, 1, 0x67, 0x64, 0x00, 0x32, 1]))).toBe("avc1.640032");
    expect(avcCodecString(new Uint8Array([1, 2, 3]))).toBe("avc1.4d4028");
  });

  it("tells keyframes", () => {
    expect(isKeyframe(new Uint8Array([0, 0, 0, 1, 0x67, 1, 0, 0, 1, 0x65, 2]))).toBe(true);
    expect(isKeyframe(new Uint8Array([0, 0, 0, 1, 0x09, 0xf0, 0, 0, 1, 0x41, 2]))).toBe(false);
  });

  it("puts the header before a picture", () => {
    expect(Array.from(withHeader(new Uint8Array([1, 2]), new Uint8Array([3])))).toEqual([1, 2, 3]);
    expect(Array.from(withHeader(null, new Uint8Array([3])))).toEqual([3]);
  });
});

describe("audio header", () => {
  it("reads channels, bits, rate and frame size", () => {
    const b = new Uint8Array(14);
    const v = new DataView(b.buffer);
    b[0] = 2;
    b[1] = 16;
    v.setUint32(2, 48000, false);
    v.setUint32(6, 480, false);
    expect(parseAudioHeader(b)).toEqual({ channels: 2, bits: 16, rate: 48000, frameSize: 480 });
    expect(parseAudioHeader(b.subarray(0, 13))).toBeNull();
    expect(parseAudioHeader(new Uint8Array(14))).toBeNull();
  });
});

describe("text lines", () => {
  it("reads stage, error, rumble, light and stats", () => {
    expect(parseServerText('{"stage":"streaming"}')).toEqual({ stage: "streaming" });
    expect(parseServerText('{"error":"gone","stage":"idle"}')).toEqual({ stage: "idle", error: "gone" });
    expect(parseServerText('{"rumble":[255,0]}')).toEqual({ rumble: [255, 0] });
    expect(parseServerText('{"light":[0,0,64]}')).toEqual({ light: [0, 0, 64] });
    expect(parseServerText('{"stats":{"frames":60}}')).toEqual({ stats: { frames: 60 } });
    expect(parseServerText('{"pong":12}')).toEqual({ pong: 12 });
  });

  it("reads the passcode ask, the keyboard and a picture request", () => {
    expect(parseServerText('{"stage":"passcode","retry":true,"wait_s":180}')).toEqual({
      stage: "passcode",
      retry: true,
      waitS: 180,
    });
    expect(parseServerText('{"stage":"passcode"}')).toEqual({ stage: "passcode", retry: false });
    expect(parseServerText('{"keyboard":{"open":true,"text":"ab"}}')).toEqual({ keyboard: { open: true, text: "ab" } });
    expect(parseServerText('{"keyboard":{"open":false}}')).toEqual({ keyboard: { open: false } });
    expect(parseServerText('{"keyboard":{"text":5}}')).toEqual({ keyboard: {} });
    expect(parseServerText('{"snapshot":{"id":3,"format":"png"}}')).toEqual({ snapshot: { id: 3, format: "png" } });
  });

  it("ignores what it does not know", () => {
    expect(parseServerText("not json")).toEqual({});
    expect(parseServerText("[1]")).toEqual({});
    expect(parseServerText('{"stage":"dancing","rumble":[300,0],"light":[1]}')).toEqual({});
  });
});
