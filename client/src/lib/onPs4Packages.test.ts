import { describe, expect, it } from "vitest";
import type { ConsolePackage } from "../api/engine";
import { installAllPaths, isCopy } from "./onPs4Packages";

const pkg = (path: string, o: Partial<ConsolePackage>): ConsolePackage => ({
  path,
  drive: "/data",
  file: path.split("/").pop() ?? "",
  size: 1,
  contentId: path,
  titleId: "CUSA00001",
  title: "",
  kind: "game",
  version: "01.00",
  category: "",
  appVer: "",
  pkgVer: "",
  systemVer: "",
  contentType: "",
  hasIcon: false,
  onPs4: "not_installed",
  unread: "", parts: [],
  ...o,
});

describe("Install all", () => {
  it("takes the game, its updates in order, then add-ons", () => {
    const list = [
      pkg("/data/dlc.pkg", { kind: "addon", onPs4: "needs_game" }),
      pkg("/data/u2.pkg", { kind: "update", onPs4: "needs_game", version: "01.10" }),
      pkg("/data/u1.pkg", { kind: "update", onPs4: "needs_game", version: "01.09" }),
      pkg("/data/game.pkg", {}),
    ];
    expect(installAllPaths(list, new Set())).toEqual(["/data/game.pkg", "/data/u1.pkg", "/data/u2.pkg", "/data/dlc.pkg"]);
  });

  it("leaves out what is there, what waits in the list, what needs a game, and what could not be read", () => {
    const list = [
      pkg("/data/have.pkg", { onPs4: "installed" }),
      pkg("/data/old.pkg", { kind: "update", onPs4: "older_or_same" }),
      pkg("/data/listed.pkg", { titleId: "CUSA00002" }),
      pkg("/data/orphan.pkg", { kind: "addon", titleId: "CUSA00009", onPs4: "needs_game" }),
      pkg("/data/broken.pkg", { kind: "other", unread: "not a PS4 package", onPs4: undefined }),
    ];
    expect(installAllPaths(list, new Set(["/data/listed.pkg"]))).toEqual([]);
  });

  it("installs a package that is on two drives once", () => {
    const list = [pkg("/data/a.pkg", { contentId: "X" }), pkg("/mnt/usb0/a.pkg", { contentId: "X" })];
    expect(installAllPaths(list, new Set())).toEqual(["/data/a.pkg"]);
  });
});

it("only what is on the PS4's own storage is a copy to clear", () => {
  expect(isCopy("/data/pkg/a.pkg")).toBe(true);
  expect(isCopy("/mnt/usb0/a.pkg")).toBe(false);
  expect(isCopy("/mnt/ext0/a.pkg")).toBe(false);
});
