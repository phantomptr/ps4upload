import { describe, expect, it } from "vitest";
import type { PreflightItem } from "../api/engine";
import { checkedOrder, gamesOverGames, installOrder, type OrderFacts } from "./installOrder";

const item = (path: string, kind: string, titleId = "CUSA00001", installed = false): PreflightItem =>
  ({
    path,
    file: path,
    why: "",
    ok: !installed,
    pkg: { kind, titleId, version: "01.00" },
    checks: [{ check: "installed", state: installed ? "warn" : "ok", facts: {} }],
  }) as unknown as PreflightItem;

describe("installOrder", () => {
  it("puts games before updates before add-ons, whatever order they were dropped in", () => {
    const facts: Record<string, OrderFacts> = {
      "/a/dlc.pkg": { kind: "addon" },
      "/a/up10.pkg": { kind: "update", titleId: "T", version: "01.10" },
      "/a/z-up2.pkg": { kind: "update", titleId: "T", version: "01.02" },
      "/a/zgame.pkg": { kind: "game" },
      "/a/junk.pkg": {},
    };
    expect(installOrder(Object.keys(facts), (p) => facts[p])).toEqual([
      "/a/zgame.pkg",
      "/a/z-up2.pkg",
      "/a/up10.pkg",
      "/a/dlc.pkg",
      "/a/junk.pkg",
    ]);
  });

  it("puts a backport that is a whole game after the game", () => {
    const items = [item("C:\\x\\A Game Backport 5.05.pkg", "game"), item("C:\\x\\A Game.pkg", "game")];
    expect(checkedOrder(items.map((i) => i.path), items)).toEqual(["C:\\x\\A Game.pkg", "C:\\x\\A Game Backport 5.05.pkg"]);
  });
});

describe("gamesOverGames", () => {
  it("finds games that are on the PS4 already and games listed twice", () => {
    const r = gamesOverGames([
      item("/a.pkg", "game", "CUSA00001", true),
      item("/b.pkg", "game", "CUSA00002"),
      item("/b2.pkg", "game", "CUSA00002"),
      item("/c.pkg", "update", "CUSA00002", true),
    ]);
    expect(r).toEqual({ installed: ["/a.pkg"], twice: ["/b.pkg", "/b2.pkg"] });
  });
});
