import { describe, expect, it } from "vitest";
import type { LibraryPackage, Preflight, PreflightCheck, PreflightItem } from "../api/engine";
import { preflightLines, splitPreflight } from "./preflight";

function pkg(kind: LibraryPackage["kind"]): LibraryPackage {
  return {
    path: "/p/x.pkg",
    file: "x.pkg",
    size: 100,
    contentId: "UP0001-CUSA00001_00-GAME000000000000",
    titleId: "CUSA00001",
    title: "Some Game",
    kind,
    version: "01.02",
    category: kind === "update" ? "gp" : "gd",
    appVer: "01.02",
    pkgVer: "01.02",
    systemVer: "11.00",
    contentType: "PS4GD",
    hasIcon: false,
  };
}

function check(check: string, state: PreflightCheck["state"], facts: Record<string, unknown> = {}): PreflightCheck {
  return { check, state, facts };
}

function item(over: Partial<PreflightItem>): PreflightItem {
  return { path: "/p/x.pkg", file: "x.pkg", pkg: pkg("game"), why: "", ok: false, checks: [], ...over };
}

describe("preflightLines", () => {
  it("says nothing about a package that passed", () => {
    expect(preflightLines(item({ ok: true, checks: [check("package", "ok"), check("space", "ok")] }))).toEqual([]);
  });

  it("says where to install a later part of a package from", () => {
    const later = item({ pkg: null, why: "…", reason: "later_part", checks: [check("package", "warn")] });
    expect(preflightLines(later)).toEqual([{ key: "pkg_later_part_alone", tone: "warn" }]);
  });

  it("words each warning with its facts", () => {
    const lines = preflightLines(
      item({
        pkg: pkg("update"),
        checks: [
          check("package", "ok"),
          check("space", "warn", { need: 100, need_total: 3 * 1024 ** 3, free: 1024 ** 3 }),
          check("firmware", "warn", { required: "11.00", firmware: "9.00" }),
          check("installed", "warn", { on_ps4: "older_or_same", installed_version: "01.05" }),
          check("base_game", "warn", { on_ps4: "needs_game" }),
        ],
      }),
    );
    expect(lines.map((l) => l.key)).toEqual([
      "preflight_space",
      "preflight_firmware",
      "preflight_update_installed",
      "preflight_needs_game_update",
    ]);
    expect(lines[0].params?.need).toMatch(/3/);
    expect(lines[1].params).toEqual({ required: "11.00", firmware: "9.00" });
    expect(lines[2].params).toEqual({ version: "01.05" });
    expect(lines.every((l) => l.tone === "warn")).toBe(true);
  });

  it("says what couldn't be checked, the games list once", () => {
    const lines = preflightLines(
      item({
        pkg: pkg("addon"),
        checks: [
          check("space", "unknown", { need: 1 }),
          check("firmware", "unknown", { required: "9.00" }),
          check("installed", "unknown"),
          check("base_game", "unknown"),
        ],
      }),
    );
    expect(lines.map((l) => l.key)).toEqual([
      "preflight_space_unknown",
      "preflight_firmware_unknown",
      "preflight_games_unknown",
    ]);
    expect(lines.every((l) => l.tone === "unknown")).toBe(true);
  });

  it("names the kind of package that is already there or missing its game", () => {
    const one = (kind: LibraryPackage["kind"], name: string) =>
      preflightLines(item({ pkg: pkg(kind), checks: [check(name, "warn")] }))[0].key;
    expect(one("game", "installed")).toBe("preflight_game_installed");
    expect(one("addon", "installed")).toBe("preflight_addon_installed");
    expect(one("addon", "base_game")).toBe("preflight_needs_game_addon");
  });

  it("says why a package can't be read or installed", () => {
    expect(preflightLines(item({ pkg: null, why: "too short", checks: [check("package", "warn")] }))).toEqual([
      { key: "preflight_unreadable", tone: "warn", params: { why: "too short" } },
    ]);
    expect(preflightLines(item({ checks: [check("package", "warn")] }))[0].key).toBe("preflight_not_installable");
  });
});

describe("splitPreflight", () => {
  it("keeps the order and parts the clear from the flagged", () => {
    const p: Preflight = {
      firmware: "9.00",
      free: 10,
      need: 3,
      ok: false,
      items: [item({ path: "/a", ok: true }), item({ path: "/b" }), item({ path: "/c", ok: true })],
    };
    const s = splitPreflight(p);
    expect(s.clear).toEqual(["/a", "/c"]);
    expect(s.flagged.map((i) => i.path)).toEqual(["/b"]);
  });
});
