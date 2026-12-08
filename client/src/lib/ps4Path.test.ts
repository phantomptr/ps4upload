import { describe, expect, it } from "vitest";
import { baseName, crumbs, join, localBaseName, normalize, parent, sortEntries, validName } from "./ps4Path";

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
