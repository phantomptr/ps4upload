import { describe, expect, it } from "vitest";
import { gamePageLink, legacyGamesLink } from "./gamesTab";

const of = (q: string) => legacyGamesLink(new URLSearchParams(q));

describe("old links to Games", () => {
  it("open the grid, filtered to what they listed", () => {
    expect(of("tab=ps4")).toEqual({ filter: "installed", strip: true });
    expect(of("tab=collection")).toEqual({ filter: "any", strip: true });
    expect(of("tab=library")).toEqual({ filter: "any", strip: true });
    expect(of("unplayed=1")).toEqual({ filter: "unplayed", strip: true });
    expect(of("console=missing")).toEqual({ filter: "missing", strip: true });
  });
  it("leave a plain address alone", () => {
    expect(of("")).toEqual({ filter: null, strip: false });
    expect(of("tab=other")).toEqual({ filter: null, strip: false });
  });
  it("name a game's page", () => {
    expect(gamePageLink("CUSA 1/2")).toBe("/games/CUSA%201%2F2");
  });
});
