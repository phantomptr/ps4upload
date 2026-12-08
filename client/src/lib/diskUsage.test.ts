import { describe, expect, it } from "vitest";
import { parseDuDir, type Volume } from "../api/engine";
import { driveChoices, folderAt, noteKey, partialKey, share, trailPath } from "./diskUsage";

const tree = parseDuDir({
  name: "data",
  bytes: 100,
  files: 3,
  dirs: 2,
  children: [
    { name: "games", bytes: 90, files: 2, dirs: 1, children: [{ name: "x", bytes: 90, note: "too_deep" }] },
    { name: "locked", bytes: 0, note: "unreadable" },
  ],
  top_files: [{ name: "a.txt", size: 10 }],
  more_files: 0,
});

const vol = (path: string): Volume => ({ path, fs: "", total: 1, free: 1, writable: true });

describe("disk usage", () => {
  it("reads the engine's tree", () => {
    expect(tree.children.map((c) => c.name)).toEqual(["games", "locked"]);
    expect(tree.topFiles).toEqual([{ name: "a.txt", size: 10 }]);
    expect(tree.children[1].note).toBe("unreadable");
    expect(parseDuDir(null)).toMatchObject({ name: "", bytes: 0, children: [] });
  });

  it("goes into a folder by its names", () => {
    expect(folderAt(tree, [])?.name).toBe("data");
    expect(folderAt(tree, ["games", "x"])?.note).toBe("too_deep");
    expect(folderAt(tree, ["nope"])).toBeNull();
    expect(trailPath("/data", ["games", "x"])).toBe("/data/games/x");
    expect(trailPath("/data/", [])).toBe("/data/");
    expect(trailPath("/", ["data"])).toBe("/data");
  });

  it("offers the PS4's storage, then its drives", () => {
    const choices = driveChoices([vol("/user"), vol("/mnt/usb1"), vol("/mnt/usb0"), vol("/mnt/ext0"), vol("/system")]);
    expect(choices.map((c) => c.path)).toEqual(["/user", "/data", "/mnt/usb0", "/mnt/usb1", "/mnt/ext0"]);
    expect(choices[2]).toMatchObject({ key: "storage_usb", params: { n: "1" } });
  });

  it("words shares, notes and early stops", () => {
    expect(share(25, 100)).toBe(25);
    expect(share(5, 0)).toBe(0);
    expect(share(200, 100)).toBe(100);
    expect(noteKey("system")).toBe("du_note_system");
    expect(noteKey("something new")).toBe("du_note_unreadable");
    expect(noteKey(undefined)).toBeNull();
    expect(partialKey("time_limit")).toBe("du_partial_time_limit");
    expect(partialKey(undefined)).toBeNull();
  });
});
