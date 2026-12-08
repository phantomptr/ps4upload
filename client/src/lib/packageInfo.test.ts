import { describe, expect, it } from "vitest";
import type { PackageDetails } from "../api/engine";
import { firmwareTooOld, packageNotes, parseFirmware } from "./packageInfo";

function details(over: Partial<PackageDetails>): PackageDetails {
  return {
    path: "/p/x.pkg",
    file: "x.pkg",
    size: 100,
    contentId: "UP0001-CUSA00001_00-GAME000000000000",
    titleId: "CUSA00001",
    title: "Some Game",
    kind: "game",
    version: "01.00",
    category: "gd",
    appVer: "01.00",
    pkgVer: "01.00",
    systemVer: "5.05",
    contentType: "PS4GD",
    hasIcon: true,
    ps4: false,
    installedVersion: "",
    ...over,
  };
}

describe("firmware", () => {
  it("reads firmware numbers", () => {
    expect(parseFirmware("9.00")).toEqual([9, 0]);
    expect(parseFirmware("11.02")).toEqual([11, 2]);
    expect(parseFirmware("")).toBeNull();
    expect(parseFirmware(undefined)).toBeNull();
    expect(parseFirmware("nine")).toBeNull();
  });

  it("compares the PS4's with the package's", () => {
    expect(firmwareTooOld("5.05", "9.00")).toBe(false);
    expect(firmwareTooOld("9.00", "9.00")).toBe(false);
    expect(firmwareTooOld("9.50", "9.00")).toBe(true);
    expect(firmwareTooOld("11.00", "9.00")).toBe(true);
    expect(firmwareTooOld("", "9.00")).toBeNull();
    expect(firmwareTooOld("5.05", undefined)).toBeNull();
  });
});

describe("packageNotes", () => {
  it("says nothing about a game without a PS4 to compare with", () => {
    expect(packageNotes(details({}))).toEqual([]);
  });

  it("warns about firmware, a missing game and a type the installer doesn't take", () => {
    const notes = packageNotes(
      details({ kind: "update", systemVer: "11.00", onPs4: "needs_game", ps4: true }),
      "9.00",
    );
    expect(notes.map((n) => n.key)).toEqual(["pkg_warn_firmware", "pkg_warn_needs_game_update"]);
    expect(notes[0].params).toEqual({ required: "11.00", firmware: "9.00" });
    expect(notes.every((n) => n.tone === "warn")).toBe(true);
    expect(packageNotes(details({ kind: "addon", onPs4: "needs_game" }))[0].key).toBe("pkg_warn_needs_game_addon");
    expect(packageNotes(details({ kind: "other", contentType: "" }))[0].key).toBe("pkg_warn_not_installable");
  });

  it("says how it stands on the PS4", () => {
    const key = (over: Partial<PackageDetails>) => packageNotes(details({ ps4: true, ...over }), "9.00")[0];
    expect(key({ onPs4: "installed" }).key).toBe("pkg_note_installed");
    expect(key({ kind: "addon", onPs4: "installed" }).key).toBe("pkg_note_addon_installed");
    expect(key({ kind: "update", onPs4: "older_or_same", installedVersion: "01.05" })).toEqual({
      key: "pkg_note_has_newer",
      tone: "info",
      params: { version: "01.05" },
    });
    expect(key({ kind: "update", onPs4: "newer", installedVersion: "01.02" }).key).toBe("pkg_note_newer_than");
    expect(key({ kind: "update", onPs4: "newer" }).key).toBe("library_badge_newer");
    expect(key({ onPs4: "not_installed" }).key).toBe("library_badge_not_on_ps4");
  });
});
