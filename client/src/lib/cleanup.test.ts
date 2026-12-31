import { describe, expect, it } from "vitest";
import { parseCleanupItem, type CleanupItem } from "../api/engine";
import { groupLeftovers, leafName, leftoversByGame, pickedTotal, withoutPaths } from "./cleanup";

const item = (path: string, kind: CleanupItem["kind"], size: number): CleanupItem => ({ path, kind, size, mtime: 0 });

const items = [
  item("/data/pkg/a.pkg", "package", 100),
  item("/data/pkg/b.pkg", "package", 50),
  item("/data/x.ava-part", "partial", 7),
  item("/data/empty", "empty_folder", 0),
];

describe("cleanup", () => {
  it("reads the engine's items and drops what it can't use", () => {
    expect(parseCleanupItem({ path: "/data/a.pkg", kind: "package", size: 3, mtime: 4 })).toEqual({
      ...item("/data/a.pkg", "package", 3),
      mtime: 4,
    });
    expect(parseCleanupItem({ path: "/data/a", kind: "game" })).toBeNull();
    expect(parseCleanupItem({ kind: "package" })).toBeNull();
  });

  it("groups by kind with their sizes", () => {
    const groups = groupLeftovers(items);
    expect(groups.map((g) => [g.kind, g.items.length, g.bytes])).toEqual([
      ["package", 2, 150],
      ["partial", 1, 7],
      ["empty_folder", 1, 0],
    ]);
    expect(groupLeftovers([])).toEqual([]);
  });

  it("groups by game, the most space first, and what is no game's for certain last", () => {
    const of = (titleId: string | undefined, i: CleanupItem): CleanupItem => ({ ...i, titleId });
    const groups = leftoversByGame([
      of(undefined, item("/data/pkg/unknown.pkg", "package", 900)),
      of("CUSA00001", item("/data/pkg/a.pkg", "package", 5)),
      of("CUSA00002", item("/data/pkg/b.pkg", "package", 50)),
      of("CUSA00001", item("/data/a.ava-part", "partial", 7)),
    ]);
    expect(groups.map((g) => [g.titleId, g.items.map((i) => i.path), g.bytes])).toEqual([
      ["CUSA00002", ["/data/pkg/b.pkg"], 50],
      ["CUSA00001", ["/data/pkg/a.pkg", "/data/a.ava-part"], 12],
      [null, ["/data/pkg/unknown.pkg"], 900],
    ]);
    expect(leftoversByGame([])).toEqual([]);
  });

  it("reads the game the engine says, and none when it says none", () => {
    expect(parseCleanupItem({ path: "/data/a.pkg", kind: "package", size: 3, mtime: 4, title_id: "CUSA00001" })?.titleId).toBe("CUSA00001");
    expect(parseCleanupItem({ path: "/data/a.pkg", kind: "package", size: 3, mtime: 4 })).not.toHaveProperty("titleId");
  });

  it("adds up what is picked and drops what is gone", () => {
    const picked = new Set(["/data/pkg/a.pkg", "/data/x.ava-part", "/data/none"]);
    expect(pickedTotal(items, picked)).toEqual({ count: 2, bytes: 107 });
    expect(withoutPaths(items, picked).map((i) => i.path)).toEqual(["/data/pkg/b.pkg", "/data/empty"]);
  });

  it("names an item by its last part", () => {
    expect(leafName("/data/pkg/a.pkg")).toBe("a.pkg");
    expect(leafName("/data/empty/")).toBe("empty");
  });
});
