import { describe, expect, it } from "vitest";
import { HINT_AFTER_MS, LINK_100_BPS, etaParts, slowCause, slowInstallKey } from "./slowHint";

const MIB = 1024 * 1024;

describe("slowCause", () => {
  it("says nothing before half a minute, or without a measured cause", () => {
    expect(slowCause({ bytesPerSec: MIB, bottleneck: "disk", sustainedMs: HINT_AFTER_MS - 1, capMbps: null })).toBeNull();
    expect(slowCause({ bytesPerSec: MIB, bottleneck: undefined, sustainedMs: HINT_AFTER_MS, capMbps: null })).toBeNull();
    // A full receive window says too little by itself.
    expect(slowCause({ bytesPerSec: MIB, bottleneck: "memory", sustainedMs: HINT_AFTER_MS, capMbps: null })).toBeNull();
  });

  it("names what holds a slow upload back, but not a fast one", () => {
    expect(slowCause({ bytesPerSec: MIB, bottleneck: "disk", sustainedMs: HINT_AFTER_MS, capMbps: null })).toBe("disk");
    expect(slowCause({ bytesPerSec: LINK_100_BPS * 2, bottleneck: "network", sustainedMs: HINT_AFTER_MS, capMbps: null })).toBeNull();
  });

  it("knows the speed of a full 100 Mbit link", () => {
    const at = { bottleneck: "network" as const, sustainedMs: HINT_AFTER_MS, capMbps: null };
    for (const mb of [9.6, 11, 11.8]) expect(slowCause({ ...at, bytesPerSec: mb * 1e6 })).toBe("hundred");
    expect(slowCause({ ...at, bytesPerSec: 6e6 })).toBe("network");
    expect(slowCause({ ...at, bytesPerSec: 30e6 })).toBeNull();
    // A slow drive can run at that speed too, and says so itself.
    expect(slowCause({ ...at, bottleneck: "disk", bytesPerSec: 11e6 })).toBe("disk");
  });

  it("says a speed limit holds it back when it runs at the limit", () => {
    expect(slowCause({ bytesPerSec: 4 * MIB, bottleneck: "network", sustainedMs: HINT_AFTER_MS, capMbps: 4 })).toBe("cap");
    expect(slowCause({ bytesPerSec: MIB, bottleneck: "network", sustainedMs: HINT_AFTER_MS, capMbps: 4 })).toBeNull();
  });
});

describe("etaParts", () => {
  it("splits the time left into sending and the PS4 writing", () => {
    const e = etaParts({ bytesTotal: 1000, bytesSent: 600, bytesDone: 200, speedBps: 10, writtenBps: 4 });
    expect(e).toEqual({ transfer: 40, commit: 160, total: 200 });
  });

  it("takes the PS4 to keep up without a writing pace, and waits for a speed", () => {
    expect(etaParts({ bytesTotal: 100, bytesSent: 50, bytesDone: 50, speedBps: 5, writtenBps: 0 })).toEqual({
      transfer: 10,
      commit: 0,
      total: 10,
    });
    expect(etaParts({ bytesTotal: 100, bytesSent: 50, bytesDone: 50, speedBps: 0 })).toBeNull();
  });
});

describe("why a running install is slow", () => {
  it("names the drive here or a 100 Mbit link, and nothing it can't know", () => {
    expect(slowInstallKey({ bytesPerSec: 11_000_000, reading: false })).toBe("install_slow_hundred");
    expect(slowInstallKey({ bytesPerSec: 20_000_000, reading: true })).toBe("install_slow_source");
    // The PS4 took it slowly: its drive or the network, no telling which.
    expect(slowInstallKey({ bytesPerSec: 30_000_000, reading: false })).toBeNull();
    expect(slowInstallKey({ bytesPerSec: 110_000_000, reading: true })).toBeNull();
    expect(slowInstallKey(null)).toBeNull();
  });
});
