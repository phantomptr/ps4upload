import { describe, expect, it } from "vitest";
import { fromQueueItem, partName } from "./install";
import { mayBeLaterPart } from "./pkgParts";

const named = (...names: string[]) => names.map((name) => ({ name }));

describe("a package in parts on the PS4", () => {
  it("a numbered file is a later part only beside its first one", () => {
    const set = named("Game_0.pkg", "Game_1.pkg", "Game_10.pkg", "Other_1.pkg", "Game.pkg");
    expect(set.map((f) => mayBeLaterPart(f.name, set))).toEqual([false, true, true, false, false]);
    expect(mayBeLaterPart("A_01.PKG", named("A_00.PKG"))).toBe(true);
    expect(mayBeLaterPart("A_1.pkg", named("B_0.pkg", "A_2.pkg"))).toBe(false);
  });

  it("names the part the PS4 is missing, whatever its name is", () => {
    expect(partName("a part of this package is missing: My: game_2.pkg")).toBe("My: game_2.pkg");
    expect(partName("odd")).toBe("?");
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
