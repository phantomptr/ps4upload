import { describe, expect, it } from "vitest";
import { relPathOf } from "./browserUpload";
import { groupDropped } from "./droppedFiles";

const file = (fullPath: string) =>
  ({ isDirectory: false, fullPath, file: (ok: (f: File) => void) => ok(new File(["x"], fullPath.split("/").pop()!)) }) as unknown as FileSystemEntry;
/** A folder that hands out one entry at a time, as a browser does with many. */
const dir = (fullPath: string, children: FileSystemEntry[]) =>
  ({
    isDirectory: true,
    fullPath,
    createReader: () => {
      const left = [...children];
      return { readEntries: (ok: (e: FileSystemEntry[]) => void) => ok(left.splice(0, 1)) };
    },
  }) as unknown as FileSystemEntry;

describe("files dropped on the page", () => {
  it("go loose files first, then each folder with its files' places", async () => {
    const groups = await groupDropped([dir("/Game", [file("/Game/a.txt"), dir("/Game/sub", [file("/Game/sub/b.txt")])]), file("/one.pkg"), new File(["y"], "two.pkg")]);
    expect(groups.map((g) => g.map((f) => relPathOf(f) || f.name))).toEqual([["one.pkg", "two.pkg"], ["Game/a.txt", "Game/sub/b.txt"]]);
  });
  it("an empty folder is nothing to send", async () => {
    expect(await groupDropped([dir("/Empty", [])])).toEqual([]);
  });
});
