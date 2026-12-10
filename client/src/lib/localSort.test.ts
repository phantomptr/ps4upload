import { describe, expect, it } from "vitest";
import type { LocalEntry } from "../api/engine";
import { parseLocalSort, sortLocal } from "./localSort";

const e = (name: string, mtime: number, kind: LocalEntry["kind"] = "file"): LocalEntry => ({ name, mtime, kind, size: 1 });

describe("the order of files on this computer", () => {
  const list = [e("b.pkg", 10), e("A.pkg", 5), e("new.pkg", 99), e("old", 1, "dir"), e("games", 50, "dir")];
  it("is by name, folders first", () => {
    expect(sortLocal(list, "name").map((x) => x.name)).toEqual(["games", "old", "A.pkg", "b.pkg", "new.pkg"]);
  });
  it("can be the newest first, folders still first", () => {
    expect(sortLocal(list, "newest").map((x) => x.name)).toEqual(["games", "old", "new.pkg", "b.pkg", "A.pkg"]);
  });
  it("is remembered, by name until chosen", () => {
    expect(parseLocalSort("newest")).toBe("newest");
    expect(parseLocalSort(null)).toBe("name");
  });
});
