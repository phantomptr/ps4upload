import { describe, expect, it } from "vitest";
import { groupSaves } from "./saves";

describe("groupSaves", () => {
  it("puts each game's users together and adds up the sizes", () => {
    const groups = groupSaves([
      { user: "a", titleId: "CUSA1", size: 10, saves: [{ name: "SAVE0", size: 10, complete: true }] },
      { user: "a", titleId: "APOL00004", size: 1, saves: [] },
      { user: "b", titleId: "CUSA1", size: 5, saves: [{ name: "SAVE0", size: 5, complete: false }] },
    ]);
    expect(groups.map((g) => [g.titleId, g.size, g.saves.length])).toEqual([
      ["CUSA1", 15, 2],
      ["APOL00004", 1, 0],
    ]);
    expect(groups[0].saves[1]).toEqual({ name: "SAVE0", size: 5, complete: false, user: "b" });
  });
});
