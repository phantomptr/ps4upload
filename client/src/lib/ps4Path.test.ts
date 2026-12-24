import { describe, expect, it } from "vitest";
import { baseName, crumbs, join, localBaseName, normalize, needsSystemRead, parent, sortEntries, touchesFolder, typedPath, validName } from "./ps4Path";

describe("PS4 paths", () => {
  it("normalizes", () => {
    expect(normalize("")).toBe("/");
    expect(normalize("/data//pkg/")).toBe("/data/pkg");
    expect(normalize("/data/../user/./x")).toBe("/user/x");
    expect(join("/data", "a b")).toBe("/data/a b");
    expect(parent("/data/pkg")).toBe("/data");
    expect(parent("/")).toBe("/");
    expect(baseName("/data/pkg")).toBe("pkg");
  });

  it("breadcrumbs", () => {
    expect(crumbs("/data/pkg")).toEqual([
      { name: "/", path: "/" },
      { name: "data", path: "/data" },
      { name: "pkg", path: "/data/pkg" },
    ]);
    expect(crumbs("/")).toEqual([{ name: "/", path: "/" }]);
  });

  it("names", () => {
    expect(validName("New folder")).toBe(true);
    expect(validName(" ")).toBe(false);
    expect(validName("a/b")).toBe(false);
    expect(validName("..")).toBe(false);
  });

  it("local base names on either separator", () => {
    expect(localBaseName("/Users/me/Game/")).toBe("Game");
    expect(localBaseName("C:\\Games\\x.pkg")).toBe("x.pkg");
  });

  it("folders first, then names in natural order", () => {
    const sorted = sortEntries([
      { name: "b10", kind: "file" },
      { name: "z", kind: "dir" },
      { name: "b2", kind: "file" },
      { name: "A", kind: "dir" },
    ]);
    expect(sorted.map((e) => e.name)).toEqual(["A", "z", "b2", "b10"]);
  });
});

describe("the PS4's own files", () => {
  it("are what is outside the data folder and the drives (payload path_policy.c WRITE_ROOTS)", () => {
    for (const p of ["/", "/system/x", "/system_data/priv/mms/app.db", "/user/app/CUSA00001/app.pkg", "/user/home/10000000", "/data2", "/mnt/disc"]) expect(needsSystemRead(p), p).toBe(true);
    for (const p of ["/data", "/data/pkg/a.pkg", "/user/data/x", "/mnt/usb0/a", "/mnt/ext1/user/app/x"]) expect(needsSystemRead(p), p).toBe(false);
  });
});

describe("a path typed in Files", () => {
  it("may miss its first slash; what is no PS4 path is not taken", () => {
    expect(typedPath("data/pkg/")).toBe("/data/pkg");
    expect(typedPath(" /data//pkg ")).toBe("/data/pkg");
    for (const no of ["", "  ", "C:\\games", "smb://nas/games"]) expect(typedPath(no)).toBeNull();
  });
});

describe("what an upload changes in the folder on screen", () => {
  it("in it, above it and below it, and nowhere else", () => {
    expect(touchesFolder("/data/films", "/data/films/")).toBe(true);
    expect(touchesFolder("/data", "/data/Game")).toBe(true); // the folder "Game" was sent to /data
    expect(touchesFolder("/data/films/new", "/data/films")).toBe(true);
    expect(touchesFolder("/data/films2", "/data/films")).toBe(false);
    expect(touchesFolder("/mnt/usb0", "/data/films")).toBe(false);
    expect(touchesFolder("/data/films", "/")).toBe(true);
    expect(touchesFolder(undefined, "/data")).toBe(true);
  });
});
