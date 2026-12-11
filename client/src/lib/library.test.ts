import { describe, expect, it } from "vitest";
import type { LibraryPackage } from "../api/engine";
import {
  installOffer,
  kindKey,
  libraryBadge,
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
