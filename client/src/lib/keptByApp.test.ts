import { expect, it } from "vitest";
import type { FsEntry } from "../api/engine";
import { keptByApp } from "./keptByApp";

const e = (name: string, kind: FsEntry["kind"], size = 0): FsEntry => ({ name, kind, size, mtime: 0 });

it("lists the snapshots and test files with their sizes, never the keys", async () => {
  const tree: Record<string, FsEntry[]> = {
    "/data/ps4upload": [e("ava", "dir"), e("np-backup", "dir"), e("startup.log", "file", 9), e("speedtest", "file", 50), e("backups", "dir")],
    "/data/ps4upload/backups": [e("cheats", "dir")],
    "/data/ps4upload/backups/cheats": [e("1700000000", "dir")],
    "/data/ps4upload/backups/cheats/1700000000": [e("a", "file", 60), e("b", "file", 40)],
  };
  const asked: string[] = [];
  const rows = await keptByApp("ps4", async (_addr, path) => {
    asked.push(path);
    return { path, entries: tree[path] ?? [], more: false };
  });
  expect(rows).toEqual([
    { kind: "snapshots", path: "/data/ps4upload/backups", bytes: 100 },
    { kind: "tests", path: "/data/ps4upload/speedtest", bytes: 50 },
  ]);
  expect(asked).not.toContain("/data/ps4upload/ava");
});
