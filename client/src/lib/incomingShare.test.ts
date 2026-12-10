import { describe, expect, it } from "vitest";
import { folderAbove, kindFits } from "../components/PhoneFiles";
import { extractLink, parseShared, sharedFile } from "./incomingShare";

describe("what other apps share", () => {
  it("is read from the app's queue, and anything malformed is left out", () => {
    const json = JSON.stringify([
      { kind: "text", value: "Try this: https://example.com/a(1).pkg." },
      { kind: "path", value: "/storage/emulated/0/Download/Game.pkg", name: "Game.pkg" },
      { kind: "uri", value: "content://drive/1", name: "Game.zip" },
      { kind: "uri", value: "file:///data/secret", name: "x.pkg" },
      { kind: "path", value: "relative.pkg" },
      { kind: "other", value: "x" },
      null,
    ]);
    expect(parseShared(json)).toEqual([
      { kind: "text", link: "https://example.com/a(1).pkg" },
      { kind: "path", path: "/storage/emulated/0/Download/Game.pkg", name: "Game.pkg" },
      { kind: "uri", uri: "content://drive/1", name: "Game.zip" },
    ]);
    expect(parseShared("")).toEqual([]);
    expect(parseShared("{}")).toEqual([]);
  });

  it("finds the link in a sentence", () => {
    expect(extractLink("see https://a.b/c.pkg, thanks")).toBe("https://a.b/c.pkg");
    expect(extractLink("(https://a.b/c.pkg)")).toBe("https://a.b/c.pkg");
    expect(extractLink("no link here")).toBeNull();
    expect(extractLink("ftp://a.b/c")).toBeNull();
  });

  it("knows a package and an archive by name", () => {
    expect(sharedFile("Game.PKG")).toBe("package");
    expect(sharedFile("mods.7z")).toBe("archive");
    expect(sharedFile("photo.jpg")).toBe("unsupported");
  });
});

describe("the phone's files", () => {
  it("shows the kinds asked for", () => {
    expect(kindFits("a.PKG", ["pkg"])).toBe(true);
    expect(kindFits("a.txt", ["pkg"])).toBe(false);
    expect(kindFits("a")).toBe(true);
  });
  it("never goes above the storage", () => {
    const roots = ["/storage/emulated/0", "/storage/AB12-34CD"];
    expect(folderAbove("/storage/emulated/0/Download/x", roots)).toBe("/storage/emulated/0/Download");
    expect(folderAbove("/storage/emulated/0/Download/", roots)).toBe("/storage/emulated/0");
    expect(folderAbove("/storage/emulated/0", roots)).toBeNull();
    expect(folderAbove("", roots)).toBeNull();
  });
});
