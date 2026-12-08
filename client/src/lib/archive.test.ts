import { describe, expect, it } from "vitest";
import { DEFAULT_EXCLUDES, isArchivePath, needsPassword, parseExcludes, roomFor } from "./archive";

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
    ["/x/game.tar", true],
    ["/x/Game.TAR.GZ", true],
    ["/x/game.tgz", true],
    ["/x/game.tar.xz", true],
    ["/x/game.TXZ", true],
    ["/x/game.tar.zst", true],
    ["/x/game.tzst", true],
    ["/x/game.tar.bz2", true],
    ["/x/game.tbz2", true],
    ["/x/game.tbz", true],
    ["/x/game.gz", false],
    ["/x/game.xz", false],
    ["/x/game.zst", false],
    ["/x/game.bz2", false],
    ["/x/game.zip.gz", false],
    ["/x.tar/game.gz", false],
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

describe("parseExcludes", () => {
  it("one per line or comma-separated, trimmed, empty ones dropped", () => {
    expect(parseExcludes(" .DS_Store \n\n*.esbak, eboot.* ,\r\n.git/**\n")).toEqual([
      ".DS_Store",
      "*.esbak",
      "eboot.*",
      ".git/**",
    ]);
  });
  it("nothing typed is no patterns", () => {
    expect(parseExcludes("")).toEqual([]);
    expect(parseExcludes(" \n , ")).toEqual([]);
  });
  it("the defaults, one per line, read back the same", () => {
    expect(parseExcludes(DEFAULT_EXCLUDES.join("\n"))).toEqual([...DEFAULT_EXCLUDES]);
  });
});
