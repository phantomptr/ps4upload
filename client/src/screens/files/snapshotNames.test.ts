import { describe, expect, it } from "vitest";
import {
  SNAPSHOT_MAX_DEPTH,
  SNAPSHOT_NAME_MAX,
  SNAPSHOTS_KEPT_PER_NAME,
  snapshotName,
  snapshotNames,
  validSnapshotName,
} from "./snapshotNames";
import header from "../../../../payload/src/backup.h?raw";

const day = new Date(2026, 11, 1);

describe("snapshot names", () => {
  it("are the last part of the path and the day", () => {
    expect(snapshotName("/data/GoldHEN/cheats/", day)).toBe("cheats-2026-12-01");
    expect(snapshotName("/data/my game.txt", day)).toBe("my-game-txt-2026-12-01");
  });
  it("always fit and keep the day", () => {
    for (const p of ["/data/" + "x".repeat(90), "/data/ゲーム", "/"]) {
      expect(validSnapshotName(snapshotName(p, day))).toBe(true);
      expect(snapshotName(p, day)).toMatch(/-2026-12-01$/);
    }
  });
  it("are never alike in one batch", () => {
    const long = "y".repeat(40);
    const names = snapshotNames(["/data/ゲ", "/data/ム", `/data/${long}a`, `/data/${long}b`], day);
    expect(new Set(names).size).toBe(4);
    expect(names.every((n) => n.length <= SNAPSHOT_NAME_MAX && validSnapshotName(n))).toBe(true);
  });
});

describe("the limits the page names", () => {
  it("are the helper's", () => {
    expect(header).toContain(`#define BACKUPS_KEEP_PER_TAG ${SNAPSHOTS_KEPT_PER_NAME}\n`);
    expect(header).toContain(`#define BACKUP_MAX_DEPTH ${SNAPSHOT_MAX_DEPTH}\n`);
  });
});
