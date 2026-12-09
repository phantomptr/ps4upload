import { describe, expect, it } from "vitest";
import {
  filesKeyAction,
  nextSort,
  parseSort,
  pressesControl,
  pruneSelection,
  sortFiles,
  toggleSelection,
  typingIn,
} from "./filesView";

const e = (name: string, kind: string, size = 0, mtime = 0) => ({ name, kind, size, mtime });
const list = [e("b.txt", "file", 30, 3), e("Zed", "dir", 0, 1), e("a10.bin", "file", 10, 9), e("a2.bin", "file", 20, 5), e("apps", "dir", 0, 7)];
const names = (xs: { name: string }[]) => xs.map((x) => x.name);

describe("sortFiles", () => {
  it("puts folders first and sorts names naturally", () => {
    expect(names(sortFiles(list, { key: "name", dir: "asc" }))).toEqual(["apps", "Zed", "a2.bin", "a10.bin", "b.txt"]);
    expect(names(sortFiles(list, { key: "name", dir: "desc" }))).toEqual(["Zed", "apps", "b.txt", "a10.bin", "a2.bin"]);
  });
  it("sorts by size and by date, folders still first", () => {
    expect(names(sortFiles(list, { key: "size", dir: "desc" }))).toEqual(["apps", "Zed", "b.txt", "a2.bin", "a10.bin"]);
    expect(names(sortFiles(list, { key: "date", dir: "asc" }))).toEqual(["Zed", "apps", "b.txt", "a2.bin", "a10.bin"]);
  });
  it("does not change the list it was given", () => {
    const copy = [...list];
    sortFiles(list, { key: "size", dir: "asc" });
    expect(list).toEqual(copy);
  });
});

describe("nextSort and parseSort", () => {
  it("turns the same column around and starts another ascending", () => {
    expect(nextSort({ key: "name", dir: "asc" }, "name")).toEqual({ key: "name", dir: "desc" });
    expect(nextSort({ key: "name", dir: "desc" }, "size")).toEqual({ key: "size", dir: "asc" });
  });
  it("reads a saved order and falls back on junk", () => {
    expect(parseSort("date:desc")).toEqual({ key: "date", dir: "desc" });
    expect(parseSort("owner:up")).toEqual({ key: "name", dir: "asc" });
    expect(parseSort(null)).toEqual({ key: "name", dir: "asc" });
  });
});

describe("selection", () => {
  const order = ["a", "b", "c", "d"];
  it("toggles one row", () => {
    expect([...toggleSelection(new Set(), order, "b")]).toEqual(["b"]);
    expect([...toggleSelection(new Set(["b"]), order, "b")]).toEqual([]);
  });
  it("adds a range with Shift from the anchor", () => {
    expect([...toggleSelection(new Set(["d"]), order, "b", { shift: true, anchor: "d" })].sort()).toEqual(["b", "c", "d"]);
  });
  it("drops names that are gone", () => {
    expect([...pruneSelection(new Set(["a", "x"]), order)]).toEqual(["a"]);
  });
});

describe("filesKeyAction", () => {
  it("maps the modifier keys per platform", () => {
    expect(filesKeyAction({ key: "a", metaKey: true }, true)).toBe("select-all");
    expect(filesKeyAction({ key: "a", ctrlKey: true }, true)).toBeNull();
    expect(filesKeyAction({ key: "A", ctrlKey: true }, false)).toBe("select-all");
    expect(filesKeyAction({ key: "c", ctrlKey: true }, false)).toBe("copy");
    expect(filesKeyAction({ key: "x", ctrlKey: true }, false)).toBe("cut");
    expect(filesKeyAction({ key: "v", ctrlKey: true }, false)).toBe("paste");
    expect(filesKeyAction({ key: "r", metaKey: true }, true)).toBe("refresh");
    expect(filesKeyAction({ key: "r", metaKey: true, shiftKey: true }, true)).toBeNull();
  });
  it("maps the plain keys", () => {
    expect(filesKeyAction({ key: "Delete" }, true)).toBe("delete");
    expect(filesKeyAction({ key: "F2" }, false)).toBe("rename");
    expect(filesKeyAction({ key: "Backspace" }, false)).toBe("up");
    expect(filesKeyAction({ key: "Backspace", metaKey: true }, true)).toBe("delete");
    expect(filesKeyAction({ key: "Enter" }, false)).toBe("open");
    expect(filesKeyAction({ key: "Escape" }, false)).toBe("clear");
    expect(filesKeyAction({ key: "a" }, false)).toBeNull();
    expect(filesKeyAction({ key: "Delete", altKey: true }, false)).toBeNull();
  });
  it("tells fields and controls apart", () => {
    const el = (tagName: string) => ({ tagName: tagName.toUpperCase(), getAttribute: () => null }) as unknown as EventTarget;
    expect(typingIn(el("input"))).toBe(true);
    expect(typingIn(el("div"))).toBe(false);
    expect(pressesControl(el("button"))).toBe(true);
    expect(pressesControl(el("li"))).toBe(false);
    expect(typingIn(null)).toBe(false);
  });
});
