import { describe, expect, it } from "vitest";
import { addRows, alreadyThere, batchPlan, choicesFor, comesWithFirstVolume, kindOf, sameNames } from "./uploadBatch";

describe("the review list", () => {
  it("knows what each source is", () => {
    expect(kindOf("/g/a.pkg")).toBe("package");
    expect(kindOf("/g/a.zip")).toBe("archive");
    expect(kindOf("/g/game", { name: "game", kind: "dir", size: 0, mtime: 0 })).toBe("folder");
    // A folder named like an archive is a folder.
    expect(kindOf("/g/x.zip", { name: "x.zip", kind: "dir", size: 0, mtime: 0 })).toBe("folder");
    expect(kindOf("/g/readme.txt")).toBe("file");
  });

  it("an archive in parts is unpacked once, by its first part", () => {
    const set = ["/g/a.part2.rar", "/g/a.part1.rar", "/g/a.part3.rar", "/g/b.rar", "/g/b.r00", "/g/b.r01", "/g/c.rar"];
    expect(batchPlan(addRows([], set))).toEqual({ install: [], upload: [], unpack: ["/g/a.part1.rar", "/g/b.rar", "/g/c.rar"] });
    // Without the first part, or for another archive's, it is a source like any other.
    expect(comesWithFirstVolume("/g/a.part2.rar", ["/g/a.part2.rar", "/g/x.part1.rar"])).toBe(false);
    expect(comesWithFirstVolume("/g/a.part02.rar", ["/g/a.part01.rar"])).toBe(true);
    expect(comesWithFirstVolume("/g/a.part01.rar", ["/g/a.part01.rar"])).toBe(false);
    expect(comesWithFirstVolume("/g/note.r00", ["/g/other.rar"])).toBe(false);
  });

  it("installs packages and unpacks archives unless told otherwise", () => {
    const rows = addRows([], ["/g/a.pkg", "/g/b.pkg", "/g/c.zip", "/g/d.7z", "/g/save.bin", "https://x.test/l.pkg"]);
    expect(batchPlan(rows)).toEqual({
      install: ["/g/a.pkg", "/g/b.pkg", "https://x.test/l.pkg"],
      upload: ["/g/save.bin"],
      unpack: ["/g/c.zip", "/g/d.7z"],
    });
    rows[1].choice = "copy";
    rows[3].choice = "as-is";
    rows[0].include = false;
    expect(batchPlan(rows)).toEqual({
      install: ["https://x.test/l.pkg"],
      upload: ["/g/b.pkg", "/g/d.7z", "/g/save.bin"],
      unpack: ["/g/c.zip"],
    });
  });

  it("adds a source once and keeps what was chosen for it", () => {
    const rows = addRows([], ["/g/a.pkg"]);
    rows[0].choice = "copy";
    expect(addRows(rows, ["/g/a.pkg", "/g/b.txt"]).map((r) => [r.path, r.choice])).toEqual([
      ["/g/a.pkg", "copy"],
      ["/g/b.txt", null],
    ]);
  });

  it("a package in parts goes once, by its first part", () => {
    const rows = addRows([], ["/g/a.pkg.002", "/g/a.pkg.001", "/g/a.pkg.003"]);
    expect(batchPlan(rows)).toEqual({ install: ["/g/a.pkg.001"], upload: [], unpack: [] });
    expect(kindOf("/g/a.pkg.001")).toBe("package");
  });

  it("a link can only be installed", () => {
    expect(choicesFor("https://x.test/l.pkg")).toEqual([]);
  });

  it("says which sources would land on one name", () => {
    expect([...sameNames(["/a/x.txt", "/b/X.txt", "/c/y.txt"])]).toEqual(["/a/x.txt", "/b/X.txt"]);
    expect(alreadyThere("/a/x.txt", new Map([["x.txt", "file"]]))).toBe(true);
    expect(alreadyThere("/a/x.txt", null)).toBe(false);
  });
});
