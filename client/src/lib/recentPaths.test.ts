import { describe, expect, it } from "vitest";

import { openedFolder, RECENT_MAX, STEP_MS, type OpenedFolder } from "./recentPaths";

/** Opens each [path, when] in turn. */
function open(steps: [string, number][], list: string[] = []) {
  let last: OpenedFolder | null = null;
  for (const [path, at] of steps) ({ list, last } = openedFolder(list, path, last, at));
  return list;
}

describe("the folders opened lately", () => {
  it("keeps the folder reached, not the steps on the way to it", () => {
    expect(
      open([
        ["/mnt/usb0/games", 1_000],
        ["/user", 100_000],
        ["/user/home", 102_000],
        ["/user/home/1eb", 104_000],
        ["/user/home/1eb/savedata", 106_000],
      ]),
    ).toEqual(["/user/home/1eb/savedata", "/mnt/usb0/games"]);
  });

  it("keeps a folder the person stayed in, or had on the list already", () => {
    expect(open([["/data/pkg", 0], ["/data/pkg/new", STEP_MS + 1]])).toEqual(["/data/pkg/new", "/data/pkg"]);
    expect(open([["/data/pkg", 0], ["/data/pkg/other", 1_000]], ["/data", "/data/pkg"])).toEqual(["/data/pkg/other", "/data/pkg", "/data"]);
  });

  it("the root is no place to go back to, and the list is short", () => {
    expect(open([["/", 0]], ["/data"])).toEqual(["/data"]);
    expect(open(Array.from({ length: 12 }, (_, i) => [`/data/${i}`, i * 60_000]))).toHaveLength(RECENT_MAX);
  });
});
