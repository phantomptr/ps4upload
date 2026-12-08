import { describe, expect, it } from "vitest";
import { parseCapture, type Capture } from "../api/engine";
import { captureGames, downloadNames, filterCaptures, joinLocal, safeFileName } from "./captures";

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
