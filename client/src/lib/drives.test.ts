import { describe, expect, it } from "vitest";
import type { Volume } from "../api/engine";
import { LOW_SPACE_BYTES, driveRows, lowOnSpace } from "./drives";

const vol = (path: string, free: number, total: number): Volume => ({
  path,
  fs: "",
  free,
  total,
  writable: true,
});

describe("driveRows", () => {
  it("lists internal, USB drives and extended storage in order, with how full each is", () => {
    const rows = driveRows([
      vol("/mnt/usb1", 50, 100),
      vol("/data", 25, 100),
      vol("/user", 25, 100),
      vol("/mnt/ext0", 0, 200),
      vol("/mnt/usb0", 100, 100),
      vol("/system", 1, 2),
    ]);
    expect(rows.map((r) => [r.path, r.kind, r.n, r.usedPct])).toEqual([
      ["/user", "internal", 0, 75],
      ["/mnt/usb0", "usb", 1, 0],
      ["/mnt/usb1", "usb", 2, 50],
      ["/mnt/ext0", "extended", 1, 100],
    ]);
  });

  it("copes with no total", () => {
    expect(driveRows([vol("/data", 0, 0)])[0].usedPct).toBe(0);
    expect(driveRows([])).toEqual([]);
  });
});

describe("lowOnSpace", () => {
  it("is about the internal drive only", () => {
    expect(lowOnSpace(driveRows([vol("/user", LOW_SPACE_BYTES - 1, 500e9)]))).toBe(true);
    expect(lowOnSpace(driveRows([vol("/user", LOW_SPACE_BYTES, 500e9)]))).toBe(false);
    expect(lowOnSpace(driveRows([vol("/mnt/usb0", 1, 500e9)]))).toBe(false);
    expect(lowOnSpace([])).toBe(false);
  });
});
