import { describe, expect, it } from "vitest";
import { parseTitle, type CollectionTitle } from "../api/collection";
import { addOnCopy, addOnSections, doneIds, gameTab, installPhases, justInstalled, updateCopies, withInstalled, withoutAddOns } from "./gameTabs";
import type { InstallItem } from "./install";

const PS4 = "192.0.2.10";
const item = (id: string, path: string, state: InstallItem["state"], addr = PS4) => ({ id, path, state, addr }) as InstallItem;
const copy = (path: string, kind: string, version: string, on_ps4: string, content_id = "X") => ({
  path, file: path.slice(1), size: 1, content_id, title_id: "CUSA07211", title: "One", kind, version, on_ps4, newest: true,
});
const title = (over: Record<string, unknown> = {}): CollectionTitle =>
  parseTitle({
    title_id: "CUSA07211",
    name: "One",
    state: "update_available",
    installed: { version: "01.03", location: "internal", size: 1, add_ons: 1 },
    copies: [
      copy("/g.pkg", "game", "01.00", "installed"),
      copy("/u4.pkg", "update", "01.04", "newer"),
      copy("/u10.pkg", "update", "01.10", "newer"),
      copy("/d.pkg", "addon", "", "not_installed", "DLC-B"),
    ],
    add_ons: [
      { content_id: "DLC-A", title: "A", owned: false, installed: true },
      { content_id: "DLC-B", title: "B", owned: true, installed: false },
    ],
    missing_add_ons: 1,
    install_next: ["/u10.pkg", "/d.pkg"],
    ...over,
  })!;

describe("a game page's tabs", () => {
  it("open on Overview unless the address names another", () => {
    expect(gameTab("addons")).toBe("addons");
    expect(gameTab("updates")).toBe("updates");
    expect(gameTab("nope")).toBe("overview");
    expect(gameTab(null)).toBe("overview");
  });
  it("list updates newest first", () => {
    expect(updateCopies(title().copies).map((c) => c.version)).toEqual(["01.10", "01.04"]);
  });
  it("split the add-ons by what the PS4 has", () => {
    const s = addOnSections(title().addOns);
    expect(s.installed.map((a) => a.contentId)).toEqual(["DLC-A"]);
    expect(s.missing.map((a) => a.contentId)).toEqual(["DLC-B"]);
    expect(addOnCopy(title().copies, "DLC-B")?.path).toBe("/d.pkg");
    expect(addOnCopy(title().copies, "DLC-A")).toBeUndefined();
  });
});

describe("an install under way", () => {
  it("is waiting, then installing, on its own PS4 only", () => {
    const p = installPhases([item("1", "/a", "waiting"), item("2", "/b", "starting"), item("3", "/c", "waiting", "192.0.2.11"), item("4", "/d", "done")], PS4);
    expect([...p]).toEqual([["/a", "waiting"], ["/b", "installing"]]);
  });
  it("counts as installed when it ends while the page is open, until a read shows it", () => {
    const items = [item("1", "/a", "done"), item("2", "/b", "done"), item("3", "/c", "failed")];
    // "2" ended before the page opened: it was never seen under way.
    expect([...justInstalled(items, PS4, new Set(["1", "3"]), new Set())]).toEqual(["/a"]);
    expect([...justInstalled(items, PS4, new Set(["1"]), doneIds(items))]).toEqual([]);
    expect([...justInstalled(items, "192.0.2.11", new Set(["1"]), new Set())]).toEqual([]);
  });
});

describe("what just installed", () => {
  it("moves an add-on to the PS4 and an update to its version at once", () => {
    const t = withInstalled(title(), new Set(["/d.pkg", "/u10.pkg"]));
    expect(t.addOns.every((a) => a.installed)).toBe(true);
    expect(t.installed).toMatchObject({ version: "01.10", addOns: 2 });
    expect(t.copies.find((c) => c.path === "/u4.pkg")?.onPs4).toBe("older_or_same");
    expect(t.copies.find((c) => c.path === "/d.pkg")?.onPs4).toBe("installed");
    expect(t.installNext).toEqual([]);
    expect(t.state).toBe("up_to_date");
    expect(t.missingAddOns).toBe(0);
  });
  it("leaves the game as it was when nothing did, and never takes a version down", () => {
    const t = title();
    expect(withInstalled(t, new Set(["/other.pkg"]))).toBe(t);
    expect(withInstalled(title({ installed: { version: "01.20" } }), new Set(["/u4.pkg"])).installed?.version).toBe("01.20");
  });
  it("puts a game that was not there on the PS4", () => {
    const t = withInstalled(title({ installed: undefined, state: "not_installed", install_next: ["/g.pkg"] }), new Set(["/g.pkg"]));
    expect(t.installed?.version).toBe("01.00");
  });
});

describe("a deleted add-on", () => {
  it("leaves the PS4's list; one with a package here can be installed again", () => {
    const t = withoutAddOns(title(), new Set(["DLC-A"]));
    expect(t.addOns.map((a) => a.contentId)).toEqual(["DLC-B"]);
    const owned = withoutAddOns(withInstalled(title(), new Set(["/d.pkg"])), new Set(["DLC-B"]));
    expect(owned.addOns.find((a) => a.contentId === "DLC-B")?.installed).toBe(false);
    expect(owned.copies.find((c) => c.path === "/d.pkg")?.onPs4).toBe("not_installed");
  });
});
