import { describe, expect, it } from "vitest";
import type { CatalogPayload, PayloadSource, PayloadVersion } from "../../api/engine";
import { groupItems, keptCopies, libraryItems, matching, newerVersion } from "./library";

const v = (tag: string): PayloadVersion => ({ tag, file: "f.elf", path: `/p/${tag}/f.elf`, size: 3, downloadedAt: 1, sha256: "" });
const entry = (id: string, assetHint = "x.elf"): CatalogPayload => ({
  id,
  name: id,
  role: "",
  homepage: `https://example.org/${id}`,
  releasesUrl: "",
  assetHint,
});
const source = (id: string, current: string | null, kept: string[]): PayloadSource => ({
  id,
  name: id,
  host: "github.com",
  owner: "o",
  repo: id,
  assetHint: "",
  releasesUrl: `https://example.org/${id}/releases`,
  current: current ? v(current) : null,
  versions: kept.map(v),
});
const update = (latest: string, newer = true) => ({ id: "ftpsrv", name: "", current: "v1", latest, newer, error: "" });

describe("the payload library", () => {
  const items = libraryItems(
    [entry("ftpsrv"), entry("goldhen", ""), entry("brand-new")],
    [source("ftpsrv", "v2", ["v3", "v2", "v1"]), source("me-tool", null, [])],
  );

  it("shows each payload once, with its download, then the user's own sources", () => {
    expect(items.map((i) => [i.id, i.custom, i.downloadable, i.current?.tag ?? null])).toEqual([
      ["ftpsrv", false, true, "v2"],
      ["goldhen", false, false, null],
      ["brand-new", false, true, null],
      ["me-tool", true, true, null],
    ]);
  });

  it("knows the copies to go back to", () => {
    const { older, newer } = keptCopies(items[0]);
    expect([older.map((x) => x.tag), newer.map((x) => x.tag)]).toEqual([["v1"], ["v3"]]);
    expect(keptCopies(items[2])).toEqual({ older: [], newer: [] });
  });

  it("offers an update only for a release not here yet", () => {
    expect(newerVersion(items[0], update("v4"))).toBe("v4");
    expect(newerVersion(items[0], update("v3"))).toBeNull();
    expect(newerVersion(items[0], update("v4", false))).toBeNull();
    expect(newerVersion(items[2], update("v4"))).toBeNull();
    expect(newerVersion(items[0], undefined)).toBeNull();
  });

  it("groups by use, the unknown last, and searches", () => {
    expect(groupItems(items.filter((i) => !i.custom)).map((g) => [g.id, g.items.map((i) => i.id)])).toEqual([
      ["enablers", ["goldhen"]],
      ["net", ["ftpsrv"]],
      ["other", ["brand-new"]],
    ]);
    expect(matching(items, " FTP ", () => "").map((i) => i.id)).toEqual(["ftpsrv"]);
    expect(matching(items, "cheats", (i) => (i.id === "goldhen" ? "Cheats and patches" : "")).map((i) => i.id)).toEqual(["goldhen"]);
    expect(matching(items, "", () => "")).toHaveLength(4);
  });
});
