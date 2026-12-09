import { describe, expect, it } from "vitest";
import { gamePageLink, gamesTabLink, gamesTabOf } from "./gamesTab";

describe("gamesTab", () => {
  it("reads a tab from the address, the PS4's games otherwise", () => {
    expect(gamesTabOf("collection")).toBe("collection");
    expect(gamesTabOf("library")).toBe("library");
    expect(gamesTabOf("ps4")).toBe("ps4");
    expect(gamesTabOf(null)).toBe("ps4");
    expect(gamesTabOf("files")).toBe("ps4");
  });

  it("writes the addresses", () => {
    expect(gamesTabLink("ps4")).toBe("/games");
    expect(gamesTabLink("collection")).toBe("/games?tab=collection");
    expect(gamePageLink("CUSA 1/2")).toBe("/games/CUSA%201%2F2");
  });
});
