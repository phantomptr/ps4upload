import { describe, expect, it } from "vitest";
import { isPackageLink, linkName, packageName } from "./install";
import { EngineError } from "../api/engine";
import { explainError } from "./errorText";

describe("install from a link", () => {
  it("takes http(s) links only", () => {
    expect(isPackageLink("https://example.com/game.pkg")).toBe(true);
    expect(isPackageLink(" http://192.168.1.5:8080/a/b.pkg?x=1 ")).toBe(true);
    expect(isPackageLink("ftp://example.com/game.pkg")).toBe(false);
    expect(isPackageLink("/Users/me/game.pkg")).toBe(false);
    expect(isPackageLink("https://")).toBe(false);
    expect(isPackageLink("https://example.com")).toBe(false);
  });

  it("names the package by the link's file", () => {
    expect(linkName("https://h/dir/My%20Game.pkg?token=1")).toBe("My Game.pkg");
    expect(packageName("https://h/dir/My%20Game.pkg?token=1")).toBe("My Game.pkg");
    expect(packageName("/Users/me/x.pkg")).toBe("x.pkg");
    expect(explainError(new EngineError("http", "x", 502, "link_unreachable")).key).toBe("err_link_unreachable");
  });
});
