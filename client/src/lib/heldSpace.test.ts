import { describe, expect, it } from "vitest";
import type { DriveRow } from "./drives";
import { HELD_MIN, assessHeld, checkableDrives, heldLineKey, type HeldCount } from "./heldSpace";

const GIB = 1024 ** 3;
const row = (p: Partial<DriveRow>): DriveRow => ({
  path: "/mnt/usb0",
  kind: "usb",
  n: 1,
  free: 10 * GIB,
  total: 100 * GIB,
  usedPct: 90,
  fs: "exfatfs",
  device: "da0s1",
  ...p,
});
const count = (p: Partial<HeldCount>): HeldCount => ({
  usedBefore: 10 * GIB,
  usedAfter: 10 * GIB,
  filesBytes: 5 * GIB,
  files: 1,
  dirs: 1,
  skipped: 0,
  partial: false,
  ...p,
});

describe("heldSpace", () => {
  it("checks USB and extended drives, never the internal one or a drive with space kept back", () => {
    const rows = [
      row({ path: "/user", kind: "internal", n: 0 }),
      row({}),
      row({ path: "/mnt/ext0", kind: "extended" }),
      row({ path: "/mnt/ext1", kind: "extended", fs: "ufs" }),
      row({ path: "/mnt/usb1", total: 0 }),
    ];
    expect(checkableDrives(rows).map((r) => r.path)).toEqual(["/mnt/usb0", "/mnt/ext0"]);
  });

  it("a deleted package still held open is space no file uses", () => {
    const r = assessHeld(count({ usedBefore: 18 * GIB, usedAfter: 18 * GIB, filesBytes: 13 * GIB, files: 40, dirs: 10 }));
    expect(r).toEqual({ unaccounted: 5 * GIB, verdict: "held" });
  });

  it("each file's blocks beyond its size are not lost space", () => {
    // 2000 entries on a drive with large blocks: 1.5 GB more used than their sizes add up to.
    const many = assessHeld(count({ usedBefore: 50 * GIB, usedAfter: 50 * GIB, filesBytes: 48.5 * GIB, files: 1990, dirs: 10 }));
    expect(many.verdict).toBe("clear");
    expect(assessHeld(count({ usedBefore: 10, usedAfter: 10, filesBytes: 11 }))).toEqual({ unaccounted: 0, verdict: "clear" });
    expect(assessHeld(count({ usedBefore: HELD_MIN - 1, usedAfter: HELD_MIN - 1, filesBytes: 0, files: 0, dirs: 0 })).verdict).toBe("clear");
  });

  it("a drive written to during the count is not judged, and a count that missed folders cannot say", () => {
    expect(assessHeld(count({ usedAfter: 12 * GIB })).verdict).toBe("busy");
    expect(assessHeld(count({ skipped: 2 })).verdict).toBe("partial");
    expect(assessHeld(count({ partial: true })).verdict).toBe("partial");
    // ...but a drive that adds up is clear either way.
    expect(assessHeld(count({ filesBytes: 10 * GIB, skipped: 2 })).verdict).toBe("clear");
  });

  it("names each verdict's line", () => {
    expect(heldLineKey("held")).toBe("cleanup_held_found");
    expect(heldLineKey("clear")).toBe("cleanup_held_clear");
    expect(heldLineKey("partial", 3)).toBe("cleanup_held_partial");
    expect(heldLineKey("partial", 0)).toBe("cleanup_held_partial_limit");
    expect(heldLineKey("busy")).toBe("cleanup_held_busy");
  });
});
