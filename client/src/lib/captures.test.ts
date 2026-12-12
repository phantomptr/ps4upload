import { describe, expect, it } from "vitest";
import { parseCapture, type Capture } from "../api/engine";
import { captureGames, capturesOfGame, deleteState, downloadNames, filterCaptures, joinLocal, safeFileName, sortCaptures, stepIndex } from "./captures";

const cap = (path: string, kind: "photo" | "video", game: string): Capture => ({
  path,
  name: path.slice(path.lastIndexOf("/") + 1),
  kind,
  game,
  size: 1,
  mtime: 1,
  location: "internal",
  deletable: false,
});

const items = [
  cap("/user/av_contents/photo/B/1.jpg", "photo", "B"),
  cap("/user/av_contents/photo/A/1.jpg", "photo", "A"),
  cap("/user/av_contents/photo/A/2.jpg", "photo", "A"),
  cap("/user/av_contents/video/A/1.mp4", "video", "A"),
];

describe("captures", () => {
  it("finds a game's captures by its name", () => {
    expect(capturesOfGame(items, "a")).toEqual({ kind: "photo", game: "A" });
    const clip = [cap("/v/1.mp4", "video", "Game Two HD")];
    expect(capturesOfGame(clip, "Game® Two: HD")).toEqual({ kind: "video", game: "Game Two HD" });
    expect(capturesOfGame(items, "C")).toBeNull();
    expect(capturesOfGame([cap("/x", "photo", "")], "")).toBeNull();
  });

  it("reads the engine's items and drops what it can't use", () => {
    expect(
      parseCapture({ path: "/mnt/usb0/PS4/SHARE/Screenshots/G/a.jpg", kind: "photo", location: "usb", deletable: true }),
    ).toMatchObject({ name: "a.jpg", kind: "photo", game: "", location: "usb", deletable: true, size: 0 });
    expect(parseCapture({ path: "/x", kind: "audio" })).toBeNull();
    expect(parseCapture({ kind: "photo" })).toBeNull();
    expect(parseCapture(null)).toBeNull();
  });

  it("lists the games of one kind with their counts", () => {
    expect(captureGames(items, "photo")).toEqual([
      { game: "A", count: 2 },
      { game: "B", count: 1 },
    ]);
    expect(captureGames(items, "video")).toEqual([{ game: "A", count: 1 }]);
  });

  it("filters by kind and game", () => {
    expect(filterCaptures(items, "photo", null)).toHaveLength(3);
    expect(filterCaptures(items, "photo", "A")).toHaveLength(2);
    expect(filterCaptures(items, "video", "B")).toHaveLength(0);
  });

  it("gives each download its own safe name", () => {
    const names = downloadNames(items);
    expect(names.get("/user/av_contents/photo/B/1.jpg")).toBe("1.jpg");
    expect(names.get("/user/av_contents/photo/A/1.jpg")).toBe("1 (2).jpg");
    expect(names.get("/user/av_contents/photo/A/2.jpg")).toBe("2.jpg");
    expect(names.get("/user/av_contents/video/A/1.mp4")).toBe("1.mp4");
    expect(safeFileName('a:b?"c".jpg')).toBe("a_b__c_.jpg");
    expect(safeFileName("...")).toBe("capture");
  });

  it("joins a name to a folder on this computer", () => {
    expect(joinLocal("/Users/me/Pictures", "a.jpg")).toBe("/Users/me/Pictures/a.jpg");
    expect(joinLocal("/Users/me/Pictures/", "a.jpg")).toBe("/Users/me/Pictures/a.jpg");
    expect(joinLocal("C:\\Users\\me", "a.jpg")).toBe("C:\\Users\\me\\a.jpg");
  });
});

describe("sortCaptures", () => {
  const a = { ...cap("/p/a2.jpg", "photo", "A"), mtime: 30, size: 5 };
  const b = { ...cap("/p/a10.jpg", "photo", "A"), mtime: 10, size: 50 };
  const c = { ...cap("/p/b.jpg", "photo", "A"), mtime: 20, size: 5 };
  const names = (l: Capture[]) => l.map((x) => x.name);
  it("orders by date, size or name, and leaves the list as it was", () => {
    const list = [a, b, c];
    expect(names(sortCaptures(list, "newest"))).toEqual(["a2.jpg", "b.jpg", "a10.jpg"]);
    expect(names(sortCaptures(list, "oldest"))).toEqual(["a10.jpg", "b.jpg", "a2.jpg"]);
    expect(names(sortCaptures(list, "largest"))).toEqual(["a10.jpg", "a2.jpg", "b.jpg"]);
    expect(names(sortCaptures(list, "name"))).toEqual(["a2.jpg", "a10.jpg", "b.jpg"]);
    expect(names(list)).toEqual(["a2.jpg", "a10.jpg", "b.jpg"]);
  });
});

describe("stepIndex", () => {
  it("goes round at both ends", () => {
    expect(stepIndex(0, 1, 3)).toBe(1);
    expect(stepIndex(2, 1, 3)).toBe(0);
    expect(stepIndex(0, -1, 3)).toBe(2);
    expect(stepIndex(0, 1, 0)).toBe(-1);
  });
});

describe("deleteState", () => {
  it("has no Delete, but the reason, when only the PS4's own captures are picked", () => {
    expect(deleteState(2, 0, true)).toEqual({ shown: false, why: "none" });
    expect(deleteState(1, 0, false)).toEqual({ shown: false, why: "none" });
  });
  it("counts the USB copies and says the rest stay when the selection is mixed", () => {
    expect(deleteState(3, 1, true)).toEqual({ shown: true, why: "some" });
  });
  it("is a plain Delete when every pick can be deleted", () => {
    expect(deleteState(2, 2, true)).toEqual({ shown: true, why: "" });
  });
  it("with nothing picked, is there only when something listed can be deleted", () => {
    expect(deleteState(0, 0, true)).toEqual({ shown: true, why: "" });
    expect(deleteState(0, 0, false)).toEqual({ shown: false, why: "" });
  });
});
