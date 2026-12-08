import { describe, expect, it } from "vitest";
import type { Game } from "../api/engine";
import { filterGames, formatInstalled, initials, sortGames } from "./games";

function game(p: Partial<Game> & { titleId: string }): Game {
  return {
    name: p.titleId,
    contentId: "",
    version: "01.00",
    kind: "game",
    category: "gd",
    size: 0,
    installedAt: "",
    location: "internal",
    addOns: [],
    ...p,
  };
}

const list = [
  game({ titleId: "CUSA1", name: "Bravo Racing", size: 50, installedAt: "2026-01-02 10:00:00" }),
  game({ titleId: "CUSA2", name: "alpha quest", size: 900, installedAt: "2026-03-01 09:00:00" }),
  game({ titleId: "CUSA3", name: "Media Player", kind: "app", size: 10, installedAt: "" }),
  game({ titleId: "CUSA4", name: "Charlie", size: 900, installedAt: "2025-12-31 23:59:59", contentId: "EP9-CUSA4" }),
];

const ids = (g: Game[]) => g.map((x) => x.titleId);

describe("filterGames", () => {
  it("by kind", () => {
    expect(ids(filterGames(list, "", "app"))).toEqual(["CUSA3"]);
    expect(ids(filterGames(list, "", "game"))).toEqual(["CUSA1", "CUSA2", "CUSA4"]);
    expect(filterGames(list, "  ", "all")).toHaveLength(4);
  });

  it("by words in the name, title id or content id, any case", () => {
    expect(ids(filterGames(list, "QUEST alpha", "all"))).toEqual(["CUSA2"]);
    expect(ids(filterGames(list, "cusa3", "all"))).toEqual(["CUSA3"]);
    expect(ids(filterGames(list, "ep9", "all"))).toEqual(["CUSA4"]);
    expect(ids(filterGames(list, "media", "game"))).toEqual([]);
  });
});

describe("sortGames", () => {
  it("newest install first, unknown dates last", () => {
    expect(ids(sortGames(list, "newest"))).toEqual(["CUSA2", "CUSA1", "CUSA4", "CUSA3"]);
  });
  it("by name, ignoring case", () => {
    expect(ids(sortGames(list, "name", "en"))).toEqual(["CUSA2", "CUSA1", "CUSA4", "CUSA3"]);
  });
  it("biggest first, ties by name", () => {
    expect(ids(sortGames(list, "size", "en"))).toEqual(["CUSA2", "CUSA4", "CUSA1", "CUSA3"]);
  });
  it("doesn't change the list it was given", () => {
    const before = ids(list);
    sortGames(list, "name");
    expect(ids(list)).toEqual(before);
  });
});

describe("initials", () => {
  it.each([
    ["The Last Guardian", "TL"],
    ["Spotify", "SP"],
    ["7 Days", "7D"],
    ["  ", "?"],
    ["ゲーム", "ゲー"],
  ])("%s → %s", (name, want) => expect(initials(name)).toBe(want));
});

describe("formatInstalled", () => {
  it("reads the PS4's date and keeps anything else as it is", () => {
    expect(formatInstalled("2026-01-15 08:12:34", "en-US")).toMatch(/2026/);
    expect(formatInstalled("someday")).toBe("someday");
    expect(formatInstalled("")).toBe("");
  });
});
