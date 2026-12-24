import { describe, expect, it } from "vitest";
import { parseTitle, type CollectionTitle } from "../api/collection";
import type { Game } from "../api/engine";
import {
  addedAt,
  consoleCounts,
  consoleFilterOf,
  filterCounts,
  firmwareShortfall,
  gridGames,
  gridTotals,
  mergedFolders,
  updateFor,
  viewGames,
  type GamesContext,
  type GamesQuery,
} from "./collectionView";

const copy = (path: string, kind: string, over: Record<string, unknown> = {}) => ({
  path,
  file: path.slice(1),
  size: 10,
  content_id: "UP0000-CUSA00001_00-ONE",
  title_id: "CUSA00001",
  kind,
  version: "01.00",
  ...over,
});
const title = (id: string, name: string, over: Record<string, unknown> = {}): CollectionTitle =>
  parseTitle({ title_id: id, name, state: "unknown", copies: [], add_ons: [], ...over })!;
const game = (titleId: string, name: string, over: Partial<Game> = {}): Game => ({
  titleId,
  name,
  contentId: "",
  version: "01.00",
  kind: "game",
  category: "gd",
  size: 5,
  installedAt: "2026-01-15 08:12:34",
  location: "internal",
  addOns: [],
  ...over,
});

const ONE = title("CUSA00001", "One", {
  size: 30,
  installed: { version: "01.00", size: 7 },
  missing_add_ons: 1,
  copies: [
    copy("/g.pkg", "game", { system_ver: "11.00", modified: 1700000000 }),
    copy("/copy/g.pkg", "game", { system_ver: "11.00", extra: "same" }),
    copy("/u.pkg", "update", { version: "01.05", on_ps4: "newer" }),
  ],
});
const TWO = title("CUSA00002", "Two", { size: 10, copies: [copy("/two.pkg", "game", { system_ver: "5.05", modified: 1800000000 })] });
const ctx: GamesContext = { ps4: true, firmware: "9.00", cheatIds: new Set(["CUSA00003"]), playSeconds: (id) => (id === "CUSA00001" ? 60 : 0) };
const q: GamesQuery = { search: "", filter: "all", kind: "all", sort: "title-asc", console: "any" };
const all = gridGames([ONE, TWO], [game("CUSA00001", "One"), game("CUSA00003", "Three"), game("CUSA99999", "Player", { kind: "app" })]);
const names = (over: Partial<GamesQuery>) => viewGames(all, { ...q, ...over }, ctx).map((g) => g.name);

describe("the grid", () => {
  it("has each game once: here, on the PS4, or both", () => {
    expect(all.map((g) => [g.name, !!g.installed, g.onlyOnPs4])).toEqual([
      ["One", true, false],
      ["Two", false, false],
      ["Three", true, true],
      ["Player", true, true],
    ]);
    // What the PS4 lists counts before (or without) the Collection's own comparison.
    expect(gridGames([title("CUSA00003", "Three", { copies: [copy("/3.pkg", "game")] })], [game("CUSA00003", "x")])[0].installed?.version).toBe("01.00");
    expect(gridGames([ONE], null)).toHaveLength(1);
  });
  it("keeps a package without a title ID apart, by its path", () => {
    const odd = gridGames([title("", "odd", { copies: [copy("/a.pkg", "other")] }), title("", "odd", { copies: [copy("/b.pkg", "other")] })], null);
    expect(odd.map((g) => g.key)).toEqual(["/a.pkg", "/b.pkg"]);
  });
  it("filters by what the PS4 has", () => {
    expect(names({ console: "installed" })).toEqual(["One", "Player", "Three"]);
    expect(names({ console: "missing" })).toEqual(["Two"]);
    expect(names({ console: "addons" })).toEqual(["One"]);
    expect(names({ console: "firmware" })).toEqual(["One"]);
    expect(names({ console: "unplayed" })).toEqual(["Player", "Three"]);
    // No PS4 read: nothing is left out.
    expect(viewGames(all, { ...q, console: "installed" }, { ps4: false })).toHaveLength(4);
  });
  it("filters by what it is", () => {
    expect(names({ filter: "duplicates" })).toEqual(["One"]);
    expect(names({ filter: "cheats" })).toEqual(["Three"]);
    expect(names({ filter: "pkg" })).toEqual(["One", "Two"]);
    expect(names({ filter: "folder" })).toEqual([]);
    expect(names({ kind: "app" })).toEqual(["Player"]);
    expect(filterCounts(all, ctx)).toMatchObject({ all: 4, duplicates: 1, cheats: 1, pkg: 2, folder: 0 });
    expect(consoleCounts(all, ctx)).toMatchObject({ any: 4, installed: 3, missing: 1, addons: 1, update: 1, dlc: 1 });
  });
  it("searches names, IDs and files", () => {
    expect(names({ search: "cusa00002" })).toEqual(["Two"]);
    expect(names({ search: "copy g.pkg" })).toEqual(["One"]);
    expect(names({ search: "nothing" })).toEqual([]);
  });
  it("sorts", () => {
    expect(names({ sort: "title-desc" })).toEqual(["Two", "Three", "Player", "One"]);
    expect(names({ sort: "size-desc" })[0]).toBe("One");
    expect(names({ sort: "locations-desc" })[0]).toBe("One");
    expect(names({ sort: "added-desc" })[0]).toBe("Two");
    expect(names({ sort: "id-desc" })[0]).toBe("Player");
    expect(viewGames(all, { ...q, sort: "played-desc" }, { ...ctx, lastPlayed: (id) => (id === "CUSA00003" ? 9 : undefined) })[0].name).toBe("Three");
  });
  it("adds up", () => {
    expect(gridTotals(all)).toMatchObject({ games: 3, apps: 1, items: 4, size: 40, duplicates: 1 });
  });
});

describe("a filter that can't be told now", () => {
  it("narrows nothing: the grid went empty when the PS4 it asks about was off", () => {
    expect(viewGames(all, { ...q, console: "firmware" }, { ps4: true })).toHaveLength(all.length);
    expect(viewGames(all, { ...q, filter: "cheats" }, { ps4: true, cheatIds: null })).toHaveLength(all.length);
    expect(viewGames(all, { ...q, filter: "cheats" }, { ps4: true, cheatIds: new Set() })).toHaveLength(0);
  });
});

describe("a game's facts", () => {
  it("says the update an installed game can take", () => {
    expect(updateFor(all[0])).toBe("01.05");
    expect(updateFor(all[1])).toBeNull();
  });
  it("says the firmware a game needs only when every copy asks for a newer one", () => {
    expect(firmwareShortfall(ONE, "9.00")).toBe("11.00");
    expect(firmwareShortfall(ONE, "11.00")).toBeNull();
    expect(firmwareShortfall(ONE, undefined)).toBeNull();
    expect(firmwareShortfall(TWO, "9.00")).toBeNull();
  });
  it("was added when its newest file was, else when it was installed", () => {
    expect(addedAt(TWO)).toBe(1800000000000);
    expect(new Date(addedAt(all[2])).getFullYear()).toBe(2026);
    expect(addedAt(title("X", "x"))).toBe(0);
  });
});

it("takes only known console filters from a link", () => {
  expect(consoleFilterOf("installed")).toBe("installed");
  expect(consoleFilterOf("nope")).toBeNull();
});

it("adds the Library's folders to the watched ones once", () => {
  expect(mergedFolders(["/a"], ["/a", "/b"])).toEqual(["/a", "/b"]);
  expect(mergedFolders(["/a", "/b"], ["/b"])).toBeNull();
});
