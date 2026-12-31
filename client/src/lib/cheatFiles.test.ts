import { describe, expect, it } from "vitest";
import type { Cheat } from "../api/cheatsLive";
import { groupCheats } from "./cheatFiles";

const cheats = ["a.json", "a.json", "b.mc4", ""].map((file) => ({ file }) as Cheat);
const shape = (files?: string[]) => groupCheats(cheats, files).map((g) => [g.file, g.cheats.map((c) => c.at)]);

describe("groupCheats", () => {
  it("puts each cheat under its own file, also a file that has none", () => {
    expect(shape(["b.mc4", "broken.shn", "a.json"])).toEqual([
      ["b.mc4", [2]],
      ["broken.shn", []],
      ["a.json", [0, 1]],
      [null, [3]],
    ]);
  });

  it("is one plain list without files", () => {
    expect(shape()).toEqual([[null, [0, 1, 2, 3]]]);
    expect(groupCheats([], [])).toEqual([]);
  });
});
