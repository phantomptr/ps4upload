import { describe, expect, it } from "vitest";
import { isArchivePath, needsPassword, roomFor } from "./archive";

describe("isArchivePath", () => {
  it.each([
    ["/Users/me/game.zip", true],
    ["C:\\Games\\game.7z", true],
    ["/x/Game.Part1.RAR", true],
    ["/x/game.part01.rar", true],
    ["/x/game.pkg", false],
    ["/x/folder", false],
    ["/x/zip", false],
    ["/x.zip/folder", false],
    ["game.zip ", true],
    ["", false],
  ])("%s", (path, want) => {
    expect(isArchivePath(path)).toBe(want);
  });
});

describe("needsPassword", () => {
  it("asks for a .rar's password when none was given or it was wrong", () => {
    expect(needsPassword("archive_password_required")).toBe(true);
    expect(needsPassword("archive_password_wrong")).toBe(true);
  });
  it("a password-protected .zip or .7z is not asked for (not supported)", () => {
    expect(needsPassword("archive_encrypted")).toBe(false);
    expect(needsPassword(undefined)).toBe(false);
  });
});

describe("roomFor", () => {
  it("fits", () => expect(roomFor({ fits: true, freeBytes: 10 })).toBe("fits"));
  it("does not fit", () => expect(roomFor({ fits: false, freeBytes: 1 })).toBe("no_room"));
  it("free space unknown", () => {
    expect(roomFor({ fits: null, freeBytes: null })).toBe("unknown");
    expect(roomFor({ fits: true, freeBytes: null })).toBe("unknown");
  });
});
