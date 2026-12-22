import { afterEach, describe, expect, it, vi } from "vitest";

const disk = vi.hoisted(() => ({ files: {} as Record<string, number[]>, room: Infinity, perWrite: Infinity }));
vi.mock("@tauri-apps/plugin-fs", () => ({
  open: async (path: string) => {
    disk.files[path] = [];
    return {
      write: async (b: Uint8Array) => {
        const n = Math.min(b.length, disk.perWrite, disk.room - disk.files[path].length);
        disk.files[path].push(...b.subarray(0, n));
        return n;
      },
      close: async () => undefined,
    };
  },
  remove: async (path: string) => void delete disk.files[path],
}));

import { canPickFolder, canShowInFolder, downloadToPath } from "./desktop";

const asApp = (ua: string, touches = 0) => {
  vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
  vi.stubGlobal("navigator", { userAgent: ua, maxTouchPoints: touches });
};

describe("Show in folder", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("is offered in the computer app", () => {
    asApp("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15");
    expect(canShowInFolder()).toBe(true);
    asApp("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36");
    expect(canShowInFolder()).toBe(true);
  });

  it("is not offered on a phone or a tablet, where it does nothing", () => {
    asApp("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36");
    expect(canShowInFolder()).toBe(false);
    asApp("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15");
    expect(canShowInFolder()).toBe(false);
    // An iPad says it is a Mac, one that takes touches.
    asApp("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", 5);
    expect(canShowInFolder()).toBe(false);
  });

  it("is not offered in a browser tab", () => {
    vi.stubGlobal("window", {});
    expect(canShowInFolder()).toBe(false);
  });
});

describe("Picking a folder", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("is there on a computer, and not on an iPhone or in a browser", () => {
    asApp("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36");
    expect(canPickFolder()).toBe(true);
    asApp("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15");
    expect(canPickFolder()).toBe(false);
    vi.stubGlobal("window", {});
    expect(canPickFolder()).toBe(false);
  });
});

describe("a download to a file", () => {
  const answer = (bytes: number[], length = bytes.length) =>
    vi.stubGlobal("fetch", async () => new Response(new Uint8Array(bytes), { headers: { "Content-Length": String(length) } }));
  const get = () => downloadToPath("http://engine/file", "/out/a.bin", () => undefined);

  afterEach(() => {
    vi.unstubAllGlobals();
    Object.assign(disk, { files: {}, room: Infinity, perWrite: Infinity });
  });

  it("is written whole when the disk takes it in parts", async () => {
    answer([1, 2, 3, 4, 5]);
    disk.perWrite = 2;
    expect(await get()).toBe(5);
    expect(disk.files["/out/a.bin"]).toEqual([1, 2, 3, 4, 5]);
  });

  it("leaves no file when the disk is full, or not all of it came", async () => {
    answer([1, 2, 3, 4, 5]);
    disk.room = 3;
    await expect(get()).rejects.toMatchObject({ reason: "download_short" });
    expect(disk.files).toEqual({});
    disk.room = Infinity;
    answer([1, 2, 3], 5);
    await expect(get()).rejects.toMatchObject({ reason: "download_short" });
    expect(disk.files).toEqual({});
  });
});
