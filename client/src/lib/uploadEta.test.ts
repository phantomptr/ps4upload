import { describe, expect, it } from "vitest";

import {
  DEFAULT_COMMIT_MS_PER_FILE,
  DEFAULT_THROUGHPUT_MIBPS,
  computeUploadEta,
  formatEtaSeconds,
} from "./uploadEta";

const MIB = 1024 * 1024;
const GIB = 1024 * MIB;

describe("computeUploadEta", () => {
  it("is zero for an empty folder", () => {
    const eta = computeUploadEta({ fileCount: 0, totalBytes: 0 });
    expect(eta.totalSeconds).toBe(0);
    expect(eta.usedDefaults).toBe(true);
  });

  it("adds the transfer and the per-file work, from the defaults when nothing is measured", () => {
    const eta = computeUploadEta({ fileCount: 1000, totalBytes: GIB });
    expect(eta.transferSeconds).toBeCloseTo(1024 / DEFAULT_THROUGHPUT_MIBPS, 5);
    expect(eta.commitSeconds).toBeCloseTo((1000 * DEFAULT_COMMIT_MS_PER_FILE) / 1000, 5);
    expect(eta.totalSeconds).toBeCloseTo(eta.transferSeconds + eta.commitSeconds, 5);
    expect(eta.throughputDefaulted).toBe(true);
  });

  it("uses this PS4's measured speed when there is one", () => {
    const eta = computeUploadEta({ fileCount: 1, totalBytes: GIB, throughputMibps: 100 });
    expect(eta.transferSeconds).toBeCloseTo(10.24, 2);
    expect(eta.throughputDefaulted).toBe(false);
    expect(eta.usedDefaults).toBe(true);
  });

  it("falls back per figure on a broken measurement, and treats negatives as zero", () => {
    const eta = computeUploadEta({ fileCount: -5, totalBytes: -1, throughputMibps: NaN, commitMsPerFile: Infinity });
    expect(eta.totalSeconds).toBe(0);
    expect(eta.throughputDefaulted).toBe(true);
  });
});

describe("formatEtaSeconds", () => {
  it("seconds under a minute", () => {
    expect(formatEtaSeconds(0)).toBe("0 sec");
    expect(formatEtaSeconds(59.4)).toBe("59 sec");
  });
  it("minutes under an hour, rounded", () => {
    expect(formatEtaSeconds(60)).toBe("1 min");
    expect(formatEtaSeconds(750)).toBe("13 min");
  });
  it("hours and minutes", () => {
    expect(formatEtaSeconds(3600)).toBe("1 h");
    expect(formatEtaSeconds(3600 + 23 * 60)).toBe("1 h 23 min");
    expect(formatEtaSeconds(26 * 3600 + 5 * 60)).toBe("26 h");
  });
  it("a dash for what is not a time", () => {
    expect(formatEtaSeconds(-1)).toBe("—");
    expect(formatEtaSeconds(NaN)).toBe("—");
  });
});
