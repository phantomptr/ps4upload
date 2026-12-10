import { describe, expect, it } from "vitest";
import { KEPT_SCREENS, keepRecent } from "./KeptScreens";

const k = (key: string) => ({ key });

describe("the screens kept alive", () => {
  it("keeps the last six, most recent last", () => {
    let kept: Array<{ key: string }> = [];
    for (const p of ["/a", "/b", "/c", "/d", "/e", "/f", "/g"]) kept = keepRecent(kept, k(p), KEPT_SCREENS);
    expect(kept.map((x) => x.key)).toEqual(["/b", "/c", "/d", "/e", "/f", "/g"]);
  });

  it("moves a screen opened again to the end instead of keeping it twice", () => {
    const kept = keepRecent([k("/a"), k("/b"), k("/c")], k("/a"), KEPT_SCREENS);
    expect(kept.map((x) => x.key)).toEqual(["/b", "/c", "/a"]);
  });

  it("keeps the three most recent consoles' trees", () => {
    let kept: Array<{ key: string }> = [];
    for (const c of ["10.0.0.1", "10.0.0.2", "10.0.0.3", "10.0.0.1", "10.0.0.4"]) kept = keepRecent(kept, k(c), 3);
    expect(kept.map((x) => x.key)).toEqual(["10.0.0.3", "10.0.0.1", "10.0.0.4"]);
  });
});
