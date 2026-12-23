import { describe, expect, it } from "vitest";
import { parseTitle, type CollectionTitle } from "../api/collection";
import { parseGame, type CleanupItem, type ConsolePackage, type Game } from "../api/engine";
import { gibText, hasFullCopy, parseSizeGib, planSpace, planWith, roomOn, spaceCandidates, spacePlanLink, type SpaceCandidate } from "./spacePlan";

const GIB = 1024 ** 3;
const NOW = 1_800_000_000_000;
const DAY = 86_400_000;
const game = (id: string, gib: number, location = "internal") =>
  parseGame({ title_id: id, name: id, size: gib * GIB, location, kind: "game" }) as Game;
const owned = (id: string, kind = "game") => ({ titleId: id, copies: [{ kind }] }) as unknown as CollectionTitle;
const left = (path: string, kind: CleanupItem["kind"], gib: number): CleanupItem => ({ path, kind, size: gib * GIB, mtime: 0 });

describe("what can make room", () => {
  const base = {
    drive: "internal" as const,
    leftovers: [left("/data/a.ava-part", "partial", 2), left("/data/new.pkg", "package", 9), left("/data/had.pkg", "package", 3), left("/data/empty", "empty_folder", 0)],
    packages: [
      { path: "/data/new.pkg", onPs4: "not_installed" },
      { path: "/data/had.pkg", onPs4: "installed" },
    ] as ConsolePackage[],
    games: [game("CUSA00001", 40), game("CUSA00002", 30), game("CUSA00003", 50), game("CUSA00004", 60, "extended"), game("CUSA00005", 10)],
    collection: [owned("CUSA00001"), owned("CUSA00002"), owned("CUSA00003", "update"), owned("CUSA00004"), owned("CUSA00005")],
    played: { CUSA00001: { seconds: 1, lastSeen: NOW - DAY }, CUSA00002: { seconds: 1, lastSeen: NOW - 100 * DAY } },
    running: "CUSA00005",
    nowMs: NOW,
  };

  it("never offers a package that is not installed, a game without a copy, or the one running", () => {
    expect(spaceCandidates(base).map((c) => c.id)).toEqual([
      "leftover:/data/had.pkg",
      "leftover:/data/a.ava-part",
      // Played long ago first. CUSA00003 has only its update in the Collection.
      "uninstall:CUSA00002",
      "uninstall:CUSA00001",
    ]);
  });

  it("never offers a game whose only copy could not be installed again", () => {
    const copy = (more: object) => parseTitle({ title_id: "CUSA00001", name: "G", copies: [{ path: "/g.pkg", kind: "game", ...more }] }) as CollectionTitle;
    const offered = (t: CollectionTitle) => spaceCandidates({ ...base, collection: [t] }).some((c) => c.kind === "uninstall");
    expect(offered(copy({}))).toBe(true);
    // Cut off, or a part of a split package alone; and a folder, which nothing installs as it is.
    expect(offered(copy({ incomplete: true }))).toBe(false);
    expect(offered(copy({ folder: true }))).toBe(false);
    expect(hasFullCopy({ copies: [...copy({ incomplete: true }).copies, ...copy({}).copies] })).toBe(true);
  });

  it("is about one drive", () => {
    expect(spaceCandidates({ ...base, drive: "extended" }).map((c) => c.id)).toEqual(["uninstall:CUSA00004"]);
  });
});

describe("the plan", () => {
  const c = (id: string, kind: SpaceCandidate["kind"], gib: number): SpaceCandidate => ({
    id,
    kind,
    label: id,
    target: id,
    bytes: gib * GIB,
    lastPlayedMs: null,
  });
  const all = [c("l1", "leftover", 5), c("l2", "leftover", 2), c("g1", "uninstall", 20), c("g2", "uninstall", 60)];

  it("takes nothing when it fits", () => {
    const p = planSpace(all, 10 * GIB, 12 * GIB);
    expect([p.shortBytes, p.selected.size]).toEqual([0, 0]);
  });
  it("clears leftovers first, and only as much as is needed", () => {
    expect([...planSpace(all, 10 * GIB, 8.5 * GIB).selected]).toEqual(["l1"]);
    expect([...planSpace(all, 10 * GIB, 4 * GIB).selected]).toEqual(["l1", "l2"]);
  });
  it("then the one game that covers the rest", () => {
    expect([...planSpace(all, 30 * GIB, 0).selected]).toEqual(["l1", "l2", "g2"]);
  });
  it("says what is missing", () => {
    expect(planSpace(all, 100 * GIB, 0).missingBytes).toBe(13 * GIB);
    expect(planWith(all, 10 * GIB, new Set(["g1"])).missingBytes).toBe(0);
  });
});

it("sizes are GiB, rounded up", () => {
  expect(parseSizeGib("1,5")).toBe(1.5 * GIB);
  expect(parseSizeGib("-1")).toBeNull();
  expect(parseSizeGib("x")).toBeNull();
  expect(gibText(1.01 * GIB)).toBe("1.1");
  expect(spacePlanLink(0)).toBe("/cleanup?plan=1");
  expect(spacePlanLink(12.4)).toBe("/cleanup?plan=1&need=12");
});

it("a drive's room is its own", () => {
  const v = (path: string, free: number) => ({ path, fs: "", total: 100, free, writable: true });
  expect(roomOn([v("/data", 5), v("/user", 7), v("/mnt/ext0", 9)], "internal")).toBe(7);
  expect(roomOn([v("/data", 5), v("/mnt/ext0", 9)], "extended")).toBe(9);
  expect(roomOn([v("/data", 5)], "extended")).toBeNull();
});
