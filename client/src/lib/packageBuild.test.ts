import { describe, expect, it } from "vitest";
import { parseBuild, parseInspection, type LibraryPackage } from "../api/engine";
import { explainReason } from "./errorText";
import {
  buildBytes,
  buildOutcome,
  makePackageLink,
  packageLinkFor,
  stageKey,
  wholeGameOffered,
  whyKey,
} from "./packageBuild";

const pkg = (over: Partial<LibraryPackage>): LibraryPackage => ({
  path: "/g/a.pkg",
  file: "a.pkg",
  size: 1,
  contentId: "UP0000-CUSA00001_00-AAAAAAAAAAAAAAAA",
  titleId: "CUSA00001",
  title: "A",
  kind: "game",
  version: "01.00",
  category: "gd",
  appVer: "01.00",
  pkgVer: "01.00",
  systemVer: "",
  contentType: "PS4GD",
  hasIcon: false,
  ...over,
});

describe("make package", () => {
  it("words each reason a package can't be made, and leaves others to the engine", () => {
    expect(whyKey("needs_game")).toBe("mkpkg_why_needs_game");
    expect(whyKey("licence")).toBe("mkpkg_why_licence");
    expect(whyKey("something_new")).toBeNull();
    expect(whyKey(undefined)).toBeNull();
    // A refused build's reason reads the same through errorText.
    expect(explainReason("no_space", "x").key).toBe("mkpkg_err_no_space");
    expect(explainReason("not_a_pair", "x").key).toBe("mkpkg_why_not_a_pair");
  });

  it("shows a build's stage, end and progress", () => {
    expect(stageKey("verify")).toBe("mkpkg_stage_verify");
    expect(stageKey("move")).toBe("fpkg.stage.move");
    expect(buildOutcome("cancelled")).toBe("stopped");
    expect(buildOutcome("done")).toBe("done");
    expect(buildBytes(0.5, 1000)).toEqual({ bytes: 500, totalBytes: 1000 });
    expect(buildBytes(2, 0)).toEqual({ bytes: 1, totalBytes: 1 });
  });

  it("links from Library: a game alone, an update with its newest game", () => {
    expect(makePackageLink("")).toBe("/workshop");
    const game = pkg({ path: "/g/game 1.00.pkg", version: "01.00" });
    const newer = pkg({ path: "/g/game 1.10.pkg", version: "01.10" });
    const update = pkg({ path: "/g/u&1.pkg", kind: "update", version: "01.05" });
    const other = pkg({ path: "/g/other.pkg", titleId: "CUSA99999" });
    expect(packageLinkFor(game, [game])).toBe(`/workshop?source=${encodeURIComponent(game.path).replace(/%20/g, "+")}`);
    const link = packageLinkFor(update, [game, update, newer, other])!;
    const q = new URLSearchParams(link.split("?")[1]);
    expect(q.get("source")).toBe(newer.path);
    expect(q.get("update")).toBe(update.path);
    // No game for it in the library: the update alone, the game to be chosen.
    const alone = new URLSearchParams(packageLinkFor(update, [update])!.split("?")[1]);
    expect(alone.get("source")).toBeNull();
    expect(alone.get("update")).toBe(update.path);
    expect(packageLinkFor(pkg({ kind: "addon" }), [])).toBeNull();
  });

  it("offers 'the whole game' only for an update folder with no update chosen", () => {
    const i = parseInspection({ kind: "patch", package: false, can_build: false });
    expect(wholeGameOffered(i)).toBe(true);
    expect(wholeGameOffered({ ...i, package: true })).toBe(false);
    expect(wholeGameOffered({ ...i, update: "/u" })).toBe(false);
    expect(wholeGameOffered({ ...i, kind: "game" })).toBe(false);
    expect(wholeGameOffered(null)).toBe(false);
  });

  it("reads the engine's answers, whatever is missing", () => {
    const i = parseInspection({
      source: "/g",
      kind: "game",
      merge: {
        title_id: "CUSA1",
        game_version: "01.00",
        update_version: "01.05",
        replaced: 3,
        added: 1,
        kept_game_trophies: ["sce_sys/trophy/trophy00.trp"],
      },
      trophy_warnings: [
        { kind: "extra", path: "sce_sys/trophy/trophy00.trp" },
        { kind: "mismatch", ids: ["NPWR00001_00"], files: ["trophy00.trp", "trophy02.trp"] },
        { kind: "unreadable" },
        { kind: "other", path: "x" },
      ],
      can_build: true,
      free: 10,
      needed: 5,
      room: true,
      output: "/g.pkg",
    });
    expect(i.merge?.updateVersion).toBe("01.05");
    expect(i.merge?.keptGameTrophies).toEqual(["sce_sys/trophy/trophy00.trp"]);
    expect(i.trophyWarnings).toEqual([
      { kind: "extra", path: "sce_sys/trophy/trophy00.trp" },
      { kind: "mismatch", ids: ["NPWR00001_00"], files: ["trophy00.trp", "trophy02.trp"] },
    ]);
    expect(i.canBuild && i.room && i.free === 10).toBe(true);
    const empty = parseInspection(null);
    expect(empty.kind).toBe("other");
    expect(empty.canBuild).toBe(false);
    expect(empty.free).toBeUndefined();
    expect(empty.trophyWarnings).toEqual([]);
    const b = parseBuild({ id: "pkg-1", state: "done", stage: "verify", progress: 3, size: 7 });
    expect([b.state, b.stage, b.progress, b.size]).toEqual(["done", "verify", 1, 7]);
    expect(parseBuild({ state: "weird" }).state).toBe("running");
  });

  it("reads a build in a work folder: the room there, and the move to the output folder", () => {
    expect(parseInspection({ work_free: 42 }).workFree).toBe(42);
    expect(parseInspection({ work_free: null }).workFree).toBeUndefined();
    const b = parseBuild({ id: "pkg-2", state: "running", stage: "move", moves: true });
    expect([b.stage, b.moves]).toEqual(["move", true]);
    expect(parseBuild({ stage: "verify" }).moves).toBeUndefined();
  });
});
