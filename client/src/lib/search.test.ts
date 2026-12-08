import { describe, expect, it } from "vitest";
import { parseSearch, type Game } from "../api/engine";
import { endNote, matchGames } from "./search";

describe("parseSearch", () => {
  it("reads the engine's answer, and anything odd as a failure", () => {
    const s = parseSearch({
      id: "s1",
      state: "done",
      hits: [{ path: "/data/a.pkg", name: "a.pkg", kind: "file", size: 3, mtime: 1 }, { name: "no path" }],
      scanned: 10,
      folders: 2,
      unreadable: 1,
      stopped_by: "time",
      elapsed_ms: 60000,
    });
    expect(s).toMatchObject({ id: "s1", state: "done", scanned: 10, folders: 2, unreadable: 1, stoppedBy: "time" });
    expect(s.hits).toEqual([{ path: "/data/a.pkg", name: "a.pkg", kind: "file", size: 3, mtime: 1 }]);
    expect(parseSearch({ state: "weird", stopped_by: "x" })).toMatchObject({ state: "failed", stoppedBy: null, hits: [] });
  });
});

const game = (titleId: string, name: string): Game => ({
  titleId,
  name,
  contentId: "",
  version: "01.00",
  kind: "game",
  category: "gd",
  size: 0,
  installedAt: "",
  location: "internal",
  addOns: [],
});

const GAMES = [
  game("CUSA33878", "Resident Evil 2"),
  game("CUSA07211", "Gran Turismo Sport"),
  game("CUSA00001", "Evil Within"),
];

describe("matchGames", () => {
  it("matches the name or the title ID, in any case, every word", () => {
    expect(matchGames(GAMES, "evil").map((g) => g.titleId)).toEqual(["CUSA00001", "CUSA33878"]);
    expect(matchGames(GAMES, "cusa07211").map((g) => g.name)).toEqual(["Gran Turismo Sport"]);
    expect(matchGames(GAMES, "resident 2").map((g) => g.titleId)).toEqual(["CUSA33878"]);
    expect(matchGames(GAMES, "resident 4")).toEqual([]);
  });

  it("puts an exact ID and a name that starts with the text first", () => {
    expect(matchGames(GAMES, "Re").map((g) => g.titleId)[0]).toBe("CUSA33878");
  });

  it("finds nothing for nothing typed", () => {
    expect(matchGames(GAMES, "  ")).toEqual([]);
  });
});

describe("endNote", () => {
  it("says why a search ended early", () => {
    expect(endNote("done", "results", 500, 9000, 60)).toEqual({ key: "search_stopped_results", params: { n: 500 } });
    expect(endNote("done", "time", 3, 9000, 60)).toEqual({ key: "search_stopped_time", params: { seconds: 60 } });
    expect(endNote("done", "scanned", 3, 200000, 60)?.key).toBe("search_stopped_scanned");
    expect(endNote("done", "depth", 3, 10, 60)?.key).toBe("search_stopped_depth");
    expect(endNote("cancelled", null, 3, 10, 60)?.key).toBe("search_stopped_by_you");
  });

  it("says nothing for a search that looked everywhere, or one still running or failed", () => {
    expect(endNote("done", null, 3, 10, 60)).toBeNull();
    expect(endNote("running", null, 0, 0, 0)).toBeNull();
    expect(endNote("failed", null, 0, 0, 0)).toBeNull();
  });
});
