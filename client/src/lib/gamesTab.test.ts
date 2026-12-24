import { describe, expect, it } from "vitest";
import { gamePageLink, LARGEST_GAMES_LINK, LARGEST_UNPLAYED_LINK, legacyGamesLink } from "./gamesTab";

const of = (q: string) => legacyGamesLink(new URLSearchParams(q));

describe("old links to Games", () => {
  it("open the grid, filtered to what they listed", () => {
    expect(of("tab=ps4")).toEqual({ filter: "installed", sort: null, strip: true });
    expect(of("tab=collection")).toEqual({ filter: "any", sort: null, strip: true });
    expect(of("tab=library")).toEqual({ filter: "any", sort: null, strip: true });
    expect(of("unplayed=1")).toEqual({ filter: "unplayed", sort: null, strip: true });
    expect(of("console=missing")).toEqual({ filter: "missing", sort: null, strip: true });
  });
  it("lead to the largest installed games, to find what to uninstall", () => {
    expect(of(LARGEST_GAMES_LINK.split("?")[1])).toEqual({ filter: "installed", sort: "size-desc", strip: true });
    expect(of(LARGEST_UNPLAYED_LINK.split("?")[1])).toEqual({ filter: "unplayed", sort: "size-desc", strip: true });
    expect(of("sort=none-such")).toEqual({ filter: null, sort: null, strip: true });
  });
  it("leave a plain address alone", () => {
    expect(of("")).toEqual({ filter: null, sort: null, strip: false });
    expect(of("tab=other")).toEqual({ filter: null, sort: null, strip: false });
  });
  it("name a game's page", () => {
    expect(gamePageLink("CUSA 1/2")).toBe("/games/CUSA%201%2F2");
  });
});
