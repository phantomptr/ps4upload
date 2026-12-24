import { describe, expect, it } from "vitest";
import { explainReason, partName } from "./errorText";
import { fromQueueItem } from "./install";
import { comesWithFirstPart, isCountedFirst, isInstallPath, mayBeLaterPart } from "./pkgParts";

const named = (...names: string[]) => names.map((name) => ({ name }));

describe("a package in parts on the PS4", () => {
  it("a numbered file is a later part only beside its first one", () => {
    const set = named("Game_0.pkg", "Game_1.pkg", "Game_10.pkg", "Other_1.pkg", "Game.pkg");
    expect(set.map((f) => mayBeLaterPart(f.name, set))).toEqual([false, true, true, false, false]);
    expect(mayBeLaterPart("A_01.PKG", named("A_00.PKG"))).toBe(true);
    expect(mayBeLaterPart("A_1.pkg", named("B_0.pkg", "A_2.pkg"))).toBe(false);
  });

  it("knows a set counted from .001 or .000", () => {
    expect(["Game.pkg.001", "/a/Game.PKG.000", "C:\\g\\Game.pkg.00"].every(isCountedFirst)).toBe(true);
    for (const n of ["Game.pkg", "Game.pkg.0", "Game.pkg.1", "Game.pkg.002", "Game.pkg.010", "Game.rar.001", ".pkg.001"])
      expect(isCountedFirst(n), n).toBe(false);
    expect(isInstallPath("Game.pkg") && isInstallPath("Game.pkg.001")).toBe(true);
    expect(isInstallPath("Game.pkg.002")).toBe(false);
    expect(mayBeLaterPart("G.pkg.001", named("G.pkg.000", "G.pkg.001"))).toBe(true);
    expect(mayBeLaterPart("G.pkg.001", named("G.pkg.001", "G.pkg.002"))).toBe(false);
  });

  it("the later parts picked with the first one come with it", () => {
    const set = ["/g/A.pkg.001", "/g/A.pkg.002", "/g/A.pkg.010", "/h/A.pkg.002", "/g/A.pkg.02", "/g/B.pkg", "/g/B.pkg.0", "/g/B.pkg.12"];
    expect(set.filter((p) => comesWithFirstPart(p, set))).toEqual(["/g/A.pkg.002", "/g/A.pkg.010", "/g/B.pkg.0", "/g/B.pkg.12"]);
    expect(comesWithFirstPart("/g/Z.pkg.001", ["/g/Z.pkg.000"])).toBe(true);
    // One that ends in .pkg can be a package of its own: the checks before the install tell.
    expect(comesWithFirstPart("/g/Game_1.pkg", ["/g/Game_0.pkg"])).toBe(false);
  });

  it("names the part the PS4 is missing, whatever its name is", () => {
    expect(partName("a part of this package is missing: My: game_2.pkg")).toBe("My: game_2.pkg");
    expect(partName("odd")).toBe("?");
    // Everywhere else it is shown too (the install history said "That didn't work").
    expect(explainReason("part_missing", "a part of this package is missing: Game.pkg.002")).toEqual({ key: "pkg_part_missing", params: { file: "Game.pkg.002" }, details: "" });
    const row = fromQueueItem({
      id: "q",
      console: "a",
      addr: "a",
      kind: "install",
      label: "",
      status: "failed",
      request: { path: "/mnt/usb0/Game_0.pkg" },
      runs: 1,
      info: {},
      progress: {},
      code: "part_missing",
      error: "a part of this package is missing: Game_2.pkg",
    });
    expect(row.problem).toEqual({ key: "pkg_part_missing", params: { file: "Game_2.pkg" } });
  });
});
