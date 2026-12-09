import { describe, expect, it } from "vitest";
import { MIC_CONFIG, micRecord } from "./rpMic";

describe("Remote Play microphone", () => {
  it("sends each Opus packet as an 'M' record", () => {
    expect([...new Uint8Array(micRecord(new Uint8Array([1, 2, 3])))]).toEqual([0x4d, 1, 2, 3]);
  });
  it("asks for the console's format: 48 kHz stereo, 10 ms, 32 kb/s constant (40-byte packets)", () => {
    expect(MIC_CONFIG.sampleRate).toBe(48000);
    expect(MIC_CONFIG.numberOfChannels).toBe(2);
    expect(MIC_CONFIG.opus.frameDuration).toBe(10000);
    expect((MIC_CONFIG.bitrate / 8) * 0.01).toBe(40);
  });
});
