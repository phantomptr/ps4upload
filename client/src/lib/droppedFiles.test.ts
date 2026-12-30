import { describe, expect, it } from "vitest";
import { relPathOf, SendCancelled } from "./browserUpload";
import { canPickFolder, groupDropped } from "./droppedFiles";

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
    const { groups, emptyFolders } = await groupDropped([dir("/Game", [file("/Game/a.txt"), dir("/Game/sub", [file("/Game/sub/b.txt")])]), file("/one.pkg"), new File(["y"], "two.pkg")]);
    expect(groups.map((g) => g.map((f) => relPathOf(f) || f.name))).toEqual([["one.pkg", "two.pkg"], ["Game/a.txt", "Game/sub/b.txt"]]);
    expect(emptyFolders).toBe(0);
  });
  it("an empty folder is nothing to send, and is counted, inside another one too", async () => {
    expect(await groupDropped([dir("/Empty", [])])).toEqual({ groups: [], emptyFolders: 1 });
    const some = await groupDropped([dir("/Game", [file("/Game/a.txt"), dir("/Game/empty", []), dir("/Game/sub", [dir("/Game/sub/none", [])])])]);
    expect(some.groups).toHaveLength(1);
    expect(some.emptyFolders).toBe(2);
  });
  it("a folder that is cancelled is read no further", async () => {
    const stop = new AbortController();
    stop.abort();
    await expect(groupDropped([dir("/Game", [file("/Game/a.txt")])], stop.signal)).rejects.toBeInstanceOf(SendCancelled);
  });
});

describe("picking a whole folder", () => {
  const can = (userAgent: string, maxTouchPoints = 0) => canPickFolder({ userAgent, maxTouchPoints }, true);
  const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
  const phone = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko)";
  it("works on computers", () => {
    expect(can("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0")).toBe(true);
    expect(can(`${mac} Version/17.0 Safari/605.1.15`)).toBe(true);
    expect(canPickFolder({ userAgent: "old" }, false)).toBe(false);
  });
  it("works only on phones whose picker takes folders", () => {
    expect(can(`${phone} Chrome/131.0.0.0 Mobile Safari/537.36`)).toBe(false);
    expect(can(`${phone} Chrome/132.0.0.0 Mobile Safari/537.36`)).toBe(true);
    expect(can("Mozilla/5.0 (Android 15; Mobile; rv:140.0) Gecko/140.0 Firefox/140.0")).toBe(false);
    expect(can("Mozilla/5.0 (iPhone; CPU iPhone OS 17_6 like Mac OS X) Version/17.6 Mobile Safari/604.1")).toBe(false);
    expect(can("Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) Version/18.4 Mobile Safari/604.1")).toBe(true);
    expect(can(`${mac} Version/18.3 Safari/605.1.15`, 5)).toBe(false);
    expect(can(`${mac} Version/26.0 Safari/605.1.15`, 5)).toBe(true);
  });
});
