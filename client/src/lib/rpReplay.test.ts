import { describe, expect, it } from "vitest";
import { avcCodecFromHeader, parseReplay } from "./rpReplay";

/** A snapshot as the engine's rp_replay.rs `encode` writes it. */
function snapshot(records: Array<{ kind: number; t: number; key?: boolean; data: number[] }>): ArrayBuffer {
  const parts: number[] = [..."PSRP1"].map((c) => c.charCodeAt(0));
  for (const r of records) {
    const head = new DataView(new ArrayBuffer(13));
    head.setUint8(0, r.kind);
    head.setUint32(1, Math.floor(r.t / 2 ** 32));
    head.setUint32(5, r.t >>> 0);
    head.setUint32(9, r.data.length);
    parts.push(...new Uint8Array(head.buffer));
    if (r.kind === 1) parts.push(r.key ? 1 : 0);
    parts.push(...r.data);
  }
  return new Uint8Array(parts).buffer;
}

describe("instant replay", () => {
  it("reads the engine's snapshot", () => {
    const r = parseReplay(
      snapshot([
        { kind: 0, t: 0, data: [0, 0, 1, 0x67, 0x64, 0x00, 0x1f] },
        { kind: 3, t: 0, data: [2, 16, 0, 0, 0xbb, 0x80, 0, 0, 1, 0xe0] },
        { kind: 1, t: 1000, key: true, data: [0, 0, 1, 0x65] },
        { kind: 4, t: 1500, data: [0xfc, 0xff] },
        { kind: 1, t: 2 ** 33, key: false, data: [0, 0, 1, 0x41] },
      ]),
    );
    expect(r.audio).toEqual({ channels: 2, rate: 48000 });
    expect(r.frames.map((f) => [f.kind, f.tUs, f.key])).toEqual([
      [1, 1000, true],
      [4, 1500, false],
      [1, 2 ** 33, false],
    ]);
    expect(avcCodecFromHeader(r.videoHeader)).toBe("avc1.64001f");
  });

  it("refuses anything else", () => {
    expect(() => parseReplay(new TextEncoder().encode("nope").buffer as ArrayBuffer)).toThrow("not a replay");
    const cut = snapshot([{ kind: 0, t: 0, data: [1, 2, 3] }]).slice(0, 20);
    expect(() => parseReplay(cut)).toThrow("cut short");
    expect(() => parseReplay(snapshot([]))).toThrow("no video header");
  });
});
