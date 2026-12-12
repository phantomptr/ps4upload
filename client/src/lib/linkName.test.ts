import { describe, expect, it } from "vitest";
import { isWebLink, linkSaveName } from "./linkName";

describe("linkName", () => {
  it("is saved under the link's file name", () => {
    expect(linkSaveName("https://h/dir/My%20Game.pkg?x=1#y")).toBe("My Game.pkg");
    expect(linkSaveName("http://192.0.2.7:8080/a.zip")).toBe("a.zip");
    expect(linkSaveName(" https://h/50%zz.bin ")).toBe("50%zz.bin");
  });

  it("a link that names no file has no name", () => {
    for (const no of ["https://h", "https://h/", "https://h/dir/", "https://h/%2e%2e", "https://h/a%2Fb", "nope"]) {
      expect(linkSaveName(no), no).toBeNull();
    }
  });

  it("only http and https are links", () => {
    expect(isWebLink("https://example.org/a.pkg")).toBe(true);
    expect(isWebLink(" HTTP://192.0.2.1/x")).toBe(true);
    expect(isWebLink("ftp://x/a.pkg")).toBe(false);
    expect(isWebLink("/Users/me/a.pkg")).toBe(false);
  });
});
