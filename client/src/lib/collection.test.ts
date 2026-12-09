import { describe, expect, it } from "vitest";
import { parseExtras, parseLibrary, parseTitle, type CollectionTitle } from "../api/collection";
import {
  defaultPicks,
  filterTitles,
  isScanAgainKey,
  matchesCollectionFilter,
  nextToInstall,
  pickedBytes,
  seedFolders,
  stateBadge,
} from "./collection";

describe("isScanAgainKey", () => {
  const key = (k: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>>) => ({
    key: k,
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  });
  it("is Cmd+R or Ctrl+R only", () => {
    expect(isScanAgainKey(key("r", { metaKey: true }))).toBe(true);
    expect(isScanAgainKey(key("R", { ctrlKey: true }))).toBe(true);
    expect(isScanAgainKey(key("r", {}))).toBe(false);
    expect(isScanAgainKey(key("r", { metaKey: true, shiftKey: true }))).toBe(false);
    expect(isScanAgainKey(key("k", { metaKey: true }))).toBe(false);
  });
});

/** A title as the engine sends it (API.md, "Collection"). */
const RAW = {
  title_id: "CUSA33878",
  name: "Resident Evil 2",
  state: "update_available",
  installed: { version: "01.04", location: "internal", size: 30, add_ons: 0 },
  newest_version: "01.09",
  has_package_icon: true,
  copies: [
    {
      path: "/a/re2.pkg",
      file: "re2.pkg",
      size: 100,
      content_id: "UP0102-CUSA33878_00-RE2",
      title_id: "CUSA33878",
      title: "Resident Evil 2",
      kind: "game",
      version: "01.00",
      has_icon: true,
      on_ps4: "installed",
      origin: "folder",
      place: "/a",
      newest: true,
    },
    {
      path: "/b/re2.pkg",
      file: "re2.pkg",
      size: 100,
      content_id: "UP0102-CUSA33878_00-RE2",
      title_id: "CUSA33878",
      kind: "game",
      version: "01.00",
      on_ps4: "installed",
      place: "/b",
      newest: false,
      extra: "same",
      kept: "/a/re2.pkg",
    },
    {
      path: "/b/u9.pkg",
      file: "u9.pkg",
      size: 12,
      title_id: "CUSA33878",
      kind: "update",
      version: "01.09",
      on_ps4: "newer",
      place: "/b",
      newest: true,
    },
  ],
  add_ons: [{ content_id: "DLC", title: "Costume", owned: true, installed: false }],
  missing_add_ons: 1,
  size: 212,
  reclaimable: 100,
  install_next: ["/b/u9.pkg"],
  install_next_size: 12,
  merge: { game: "/a/re2.pkg", update: "/b/u9.pkg", version: "01.09" },
};

function title(over: Partial<CollectionTitle> = {}): CollectionTitle {
  return { ...parseTitle(RAW)!, ...over };
}

describe("the engine's collection", () => {
  it("reads a title", () => {
    const t = parseTitle(RAW)!;
    expect(t.titleId).toBe("CUSA33878");
    expect(t.state).toBe("update_available");
    expect(t.installed).toEqual({ version: "01.04", location: "internal", size: 30, addOns: 0 });
    expect(t.copies).toHaveLength(3);
    expect(t.copies[1].extra).toBe("same");
    expect(t.copies[1].kept).toBe("/a/re2.pkg");
    expect(t.copies[2].onPs4).toBe("newer");
    expect(t.addOns[0]).toEqual({ contentId: "DLC", title: "Costume", owned: true, installed: false });
    expect(t.merge?.update).toBe("/b/u9.pkg");
    expect(parseTitle({})).toBeNull();
    expect(parseTitle({ name: "x", state: "weird" })!.state).toBe("unknown");
  });

  it("reads the library and the extras", () => {
    const lib = parseLibrary({
      folders: ["/a"],
      titles: [RAW, { nope: 1 }],
      ps4: true,
      ps4_error: null,
      missing_folders: ["/gone"],
      totals: { titles: 1, update_available: 1 },
    });
    expect(lib.titles).toHaveLength(1);
    expect(lib.missingFolders).toEqual(["/gone"]);
    expect(lib.totals.updateAvailable).toBe(1);
    expect(lib.ps4Error).toBeNull();
    const ex = parseExtras({
      sets: [
        { title_id: "C", name: "G", kind: "game", reason: "same", keep: "/a", extra: [{ path: "/b", size: 5 }], bytes: 5 },
        { title_id: "C", name: "G", kind: "update", reason: "older", keep: "/u9", extra: [{ path: "/u2", size: 3 }], bytes: 3 },
      ],
      trash: true,
    });
    expect(ex.sets.map((s) => s.reason)).toEqual(["same", "older"]);
    expect([...defaultPicks(ex.sets)]).toEqual(["/b"]);
    expect(pickedBytes(ex.sets, new Set(["/b", "/u2"]))).toBe(8);
  });
});

describe("the Collection screen", () => {
  it("filters, searches and sorts", () => {
    const a = title();
    const b = title({ titleId: "CUSA00001", name: "Alpha", state: "not_installed", installed: undefined, copies: [], size: 999, missingAddOns: 0 });
    const c = title({ titleId: "CUSA00002", name: "beta", state: "up_to_date", copies: [], size: 1, missingAddOns: 0 });
    expect(filterTitles([a, b, c], "", "all").map((t) => t.name)).toEqual(["Alpha", "beta", "Resident Evil 2"]);
    expect(filterTitles([a, b, c], "", "all", "size").map((t) => t.name)).toEqual(["Alpha", "Resident Evil 2", "beta"]);
    expect(filterTitles([a, b, c], "re2.pkg", "all")).toEqual([a]);
    expect(filterTitles([a, b, c], "cusa00001", "all")).toEqual([b]);
    expect(filterTitles([a, b, c], "", "not_installed")).toEqual([b]);
    expect(matchesCollectionFilter(a, "on_ps4")).toBe(true);
    expect(matchesCollectionFilter(b, "on_ps4")).toBe(false);
    expect(matchesCollectionFilter(a, "extras")).toBe(true);
    expect(matchesCollectionFilter(c, "extras")).toBe(false);
    // Up to date but an add-on to install counts as something to install.
    expect(matchesCollectionFilter(title({ state: "up_to_date", missingAddOns: 1 }), "update_available")).toBe(true);
  });

  it("says each game's status", () => {
    expect(stateBadge(title())).toEqual({ key: "collection_state_update_to", tone: "good", params: { version: "01.09" } });
    expect(stateBadge(title({ state: "not_installed" }))?.key).toBe("collection_state_not_installed");
    expect(stateBadge(title({ state: "unknown" }))).toBeNull();
  });

  it("leaves out what the install list already has", () => {
    expect(nextToInstall(title(), new Set())).toEqual({ paths: ["/b/u9.pkg"], size: 12 });
    expect(nextToInstall(title(), new Set(["/b/u9.pkg"]))).toEqual({ paths: [], size: 0 });
  });

  it("starts from the Library's folders once", () => {
    expect(seedFolders([], ["/a"], false)).toEqual(["/a"]);
    expect(seedFolders([], ["/a"], true)).toBeNull();
    expect(seedFolders(["/x"], ["/a"], false)).toBeNull();
    expect(seedFolders([], [], false)).toBeNull();
  });
});
