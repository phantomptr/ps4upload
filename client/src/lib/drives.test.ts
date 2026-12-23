import { describe, expect, it } from "vitest";
import type { Volume } from "../api/engine";
import { LOW_SPACE_BYTES, driveOf, driveRows, lowOnSpace } from "./drives";

const vol = (path: string, free: number, total: number): Volume => ({
  path,
  fs: "",
  free,
  total,
  writable: true,
});

describe("the drive a folder is on", () => {
  const all = [vol("/", 1, 2), vol("/user", 25, 100), vol("/mnt/usb0", 50, 100), vol("/mnt/ext0", 9, 10)];
  it("is the listed one it lies under, and the internal storage for /data", () => {
    expect(driveOf(all, "/mnt/usb0/games")?.path).toBe("/mnt/usb0");
    expect(driveOf(all, "/mnt/usb01")).toBeNull();
    expect(driveOf(all, "/data/pkg")?.path).toBe("/user");
    expect(driveOf([...all, vol("/data", 3, 4)], "/data/pkg")?.path).toBe("/data");
    expect(driveOf(all, "/system_data")).toBeNull();
    expect(driveOf([], "/data")).toBeNull();
  });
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

  it("gives each partition of a drive its own row, with its format and device", () => {
    const rows = driveRows([
      { ...vol("/mnt/usb0", 90, 100), fs: "msdosfs", device: "/dev/da0s1" },
      { ...vol("/mnt/usb1", 500, 2000), fs: "exfatfs", device: "/dev/da0s2" },
    ]);
    expect(rows.map((r) => [r.path, r.fs, r.device, r.free, r.total, r.usedPct])).toEqual([
      ["/mnt/usb0", "msdosfs", "da0s1", 90, 100, 10],
      ["/mnt/usb1", "exfatfs", "da0s2", 500, 2000, 75],
    ]);
    expect(driveRows([vol("/mnt/usb0", 1, 2)])[0].device).toBe("");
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
