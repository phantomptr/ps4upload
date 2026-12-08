import { describe, expect, it } from "vitest";
import type { Game, LibraryPackage, LibraryScan } from "../api/engine";
import {
  bulkTargets,
  filterGroups,
  groupPackages,
  installOffer,
  kindKey,
  libraryBadge,
  mergeScans,
  parseFolders,
  uniqueFolders,
} from "./library";

function pkg(over: Partial<LibraryPackage>): LibraryPackage {
  return {
    path: "/p/x.pkg",
    file: "x.pkg",
    size: 100,
    contentId: "",
    titleId: "CUSA00001",
    title: "",
    kind: "game",
    version: "01.00",
    category: "gd",
    appVer: "01.00",
    pkgVer: "",
    systemVer: "",
    contentType: "PS4GD",
    hasIcon: false,
    ...over,
  };
}

function game(over: Partial<Game>): Game {
  return {
    titleId: "CUSA00001",
    name: "Installed Name",
    contentId: "",
    version: "01.02",
    kind: "game",
    category: "gd",
    size: 0,
    installedAt: "",
    location: "internal",
    addOns: [],
    ...over,
  };
}

const roadGame = pkg({ path: "/p/road.pkg", file: "road.pkg", title: "Old Road", size: 5000, onPs4: "not_installed" });
const roadPatch3 = pkg({
  path: "/p/road-103.pkg",
  file: "road-103.pkg",
  kind: "update",
  version: "01.03",
  title: "Old Road",
  size: 300,
  onPs4: "needs_game",
});
const roadDlc = pkg({ path: "/p/road-dlc.pkg", file: "road-dlc.pkg", kind: "addon", title: "Map Pack", onPs4: "needs_game" });
const spacePatch10 = pkg({
  path: "/p/space-110.pkg",
  file: "space-110.pkg",
  titleId: "CUSA00002",
  kind: "update",
  version: "01.10",
  title: "Space Race",
  size: 700,
  onPs4: "newer",
});
const spacePatch9 = pkg({
  path: "/p/space-109.pkg",
  file: "space-109.pkg",
  titleId: "CUSA00002",
  kind: "update",
  version: "01.09",
  title: "Space Race",
  size: 600,
  onPs4: "older_or_same",
});
const noId = pkg({ path: "/p/odd.pkg", file: "odd.pkg", titleId: "", kind: "other", version: "" });

describe("mergeScans", () => {
  it("keeps each package and unreadable file once and names the truncated folders", () => {
    const a: LibraryScan = {
      dir: "/a",
      packages: [roadGame, roadPatch3],
      unreadable: [{ path: "/a/bad.pkg", why: "short" }],
      truncated: true,
      ps4: true,
    };
    const b: LibraryScan = {
      dir: "/b",
      packages: [roadGame, spacePatch10],
      unreadable: [{ path: "/a/bad.pkg", why: "short" }],
      truncated: false,
      ps4: true,
    };
    const m = mergeScans([a, b]);
    expect(m.packages.map((p) => p.path)).toEqual([roadGame.path, roadPatch3.path, spacePatch10.path]);
    expect(m.unreadable).toHaveLength(1);
    expect(m.truncated).toEqual(["/a"]);
  });
});

describe("groupPackages", () => {
  it("groups by title ID, names from the game package, sorts game, updates newest first, add-ons", () => {
    const groups = groupPackages([roadDlc, roadPatch3, spacePatch9, roadGame, spacePatch10, noId], [
      game({ titleId: "CUSA00002", name: "Space Race (PS4 name)", version: "01.08" }),
    ]);
    expect(groups.map((g) => g.name)).toEqual(["odd.pkg", "Old Road", "Space Race (PS4 name)"]);
    const road = groups[1];
    expect(road.packages.map((p) => p.kind)).toEqual(["game", "update", "addon"]);
    expect(road.installed).toBe(false);
    expect(road.installedVersion).toBe("");
    const space = groups[2];
    expect(space.packages.map((p) => p.version)).toEqual(["01.10", "01.09"]);
    expect(space.installed).toBe(true);
    expect(space.installedVersion).toBe("01.08");
    expect(groups[0].key).toBe("/p/odd.pkg");
  });

  it("falls back to an update's title, then the title ID", () => {
    const [g] = groupPackages([pkg({ kind: "update", title: "" })], []);
    expect(g.name).toBe("CUSA00001");
    const [h] = groupPackages([pkg({ kind: "update", title: "Patch Title" })], []);
    expect(h.name).toBe("Patch Title");
  });
});

describe("filterGroups", () => {
  const groups = groupPackages([roadGame, roadPatch3, roadDlc, spacePatch10, spacePatch9], []);
  it("filters by not on the PS4 and newer updates, dropping empty groups", () => {
    expect(filterGroups(groups, "", "missing").map((g) => g.packages.map((p) => p.path))).toEqual([[roadGame.path]]);
    expect(filterGroups(groups, "", "newer").map((g) => g.packages.map((p) => p.path))).toEqual([[spacePatch10.path]]);
    expect(filterGroups(groups, "", "all")).toHaveLength(2);
  });
  it("searches the game name, title ID and file name", () => {
    expect(filterGroups(groups, "space", "all").map((g) => g.titleId)).toEqual(["CUSA00002"]);
    expect(filterGroups(groups, "cusa00001", "all").map((g) => g.titleId)).toEqual(["CUSA00001"]);
    expect(filterGroups(groups, "road-dlc", "all")[0].packages).toEqual([roadDlc]);
    expect(filterGroups(groups, "nothing here", "all")).toEqual([]);
  });
});

describe("libraryBadge", () => {
  it("words each state", () => {
    expect(libraryBadge(roadGame, "")).toEqual({ key: "library_badge_not_on_ps4", tone: "accent" });
    expect(libraryBadge(pkg({ onPs4: "installed" }), "01.00")?.key).toBe("library_badge_on_ps4");
    expect(libraryBadge(spacePatch10, "01.03")).toEqual({
      key: "library_badge_newer_than",
      tone: "good",
      params: { version: "01.03" },
    });
    expect(libraryBadge(spacePatch10, "")?.key).toBe("library_badge_newer");
    expect(libraryBadge(spacePatch9, "01.10")?.key).toBe("library_badge_has_newer");
    expect(libraryBadge(roadPatch3, "")).toEqual({ key: "library_badge_needs_game", tone: "warn" });
    expect(libraryBadge(pkg({}), "")).toBeNull();
  });
});

describe("installOffer and kindKey", () => {
  it("never offers older or same, turns off a package whose game is missing", () => {
    expect(installOffer(spacePatch9)).toBe("no");
    expect(installOffer(roadPatch3)).toBe("needs_game");
    expect(installOffer(roadGame)).toBe("yes");
    expect(installOffer(pkg({}))).toBe("yes");
  });
  it("names the kinds", () => {
    expect(kindKey("game")).toBe("install_kind_game");
    expect(kindKey("update")).toBe("install_kind_update");
    expect(kindKey("addon")).toBe("install_kind_addon");
    expect(kindKey("other")).toBe("library_kind_other");
  });
});

describe("bulkTargets", () => {
  const groups = groupPackages([roadDlc, roadPatch3, roadGame, spacePatch10, spacePatch9], []);
  it("takes the newer updates", () => {
    expect(bulkTargets(groups, "newer")).toEqual({ paths: [spacePatch10.path], count: 1, size: 700 });
  });
  it("takes what is not on the PS4, with the updates and add-ons of a game it installs, game first", () => {
    const t = bulkTargets(groups, "missing");
    expect(t.paths).toEqual([roadGame.path, roadPatch3.path, roadDlc.path]);
    expect(t.size).toBe(5400);
  });
  it("leaves out updates whose game is neither on the PS4 nor coming", () => {
    const only = groupPackages([roadPatch3], []);
    expect(bulkTargets(only, "missing").count).toBe(0);
  });
});

describe("folders", () => {
  it("reads the remembered list safely", () => {
    expect(parseFolders(null)).toEqual([]);
    expect(parseFolders("not json")).toEqual([]);
    expect(parseFolders('{"a":1}')).toEqual([]);
    expect(parseFolders('["/a", 3, " /b ", "/a", ""]')).toEqual(["/a", "/b"]);
  });
  it("keeps each folder once", () => {
    expect(uniqueFolders(["/a", "/a", " ", "/c"])).toEqual(["/a", "/c"]);
  });
});
