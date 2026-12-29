import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const disk = vi.hoisted(() => ({ files: {} as Record<string, number[]>, room: Infinity, perWrite: Infinity }));
vi.mock("@tauri-apps/plugin-fs", () => ({
  open: async (path: string) => {
    disk.files[path] = [];
    return {
      write: async (b: Uint8Array) => {
        const n = Math.min(b.length, disk.perWrite, disk.room - disk.files[path].length);
        // A big piece only counts.
        if (n > 100_000) disk.files[path].length += n;
        else disk.files[path].push(...b.subarray(0, n));
        return n;
      },
      close: async () => undefined,
    };
  },
  remove: async (path: string) => void delete disk.files[path],
}));

const secured = vi.hoisted(() => ({ at: [] as number[], fails: "" }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, a: { path: string }) => {
    if (cmd !== "sync_file") throw new Error(cmd);
    if (secured.fails) throw new Error(secured.fails);
    secured.at.push(disk.files[a.path].length);
  },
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
    Object.assign(secured, { at: [], fails: "" });
  });

  it("is written whole when the disk takes it in parts", async () => {
    answer([1, 2, 3, 4, 5]);
    disk.perWrite = 2;
    expect(await get()).toBe(5);
    expect(disk.files["/out/a.bin"]).toEqual([1, 2, 3, 4, 5]);
  });

  it("is secured on the drive before it counts as done, and on the way when it is big", async () => {
    answer([1, 2, 3]);
    await get();
    expect(secured.at).toEqual([3]);
    secured.at = [];
    const MB = 1024 * 1024;
    let left = 150;
    vi.stubGlobal("fetch", async () => {
      const body = new ReadableStream({
        pull: (c) => (left-- > 0 ? c.enqueue(new Uint8Array(MB)) : c.close()),
      });
      return new Response(body, { headers: { "Content-Length": String(150 * MB) } });
    });
    expect(await get()).toBe(150 * MB);
    expect(secured.at.map((n) => n / MB)).toEqual([64, 128, 150]);
  });

  it("is not called done when the drive could not keep it", async () => {
    answer([1, 2, 3]);
    secured.fails = "saving /out/a.bin: Input/output error";
    await expect(get()).rejects.toThrow("Input/output error");
    expect(disk.files).toEqual({});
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

  describe("that breaks off on the way", () => {
    type Asked = { range: string | null; ifRange: string | null };
    /** Answers in turn: a function makes one, an Error is a request nobody answered. */
    const answers = (...list: (Error | (() => Response))[]) => {
      const asked: Asked[] = [];
      vi.stubGlobal("fetch", async (_: string, init?: RequestInit) => {
        const h = new Headers(init?.headers);
        asked.push({ range: h.get("Range"), ifRange: h.get("If-Range") });
        const next = list.length > 1 ? list.shift()! : list[0];
        if (next instanceof Error) throw next;
        return next();
      });
      return asked;
    };
    /** Sends `bytes`, then breaks off unless it is whole. */
    const sends = (bytes: number[], headers: Record<string, string>, status = 200, whole = false) => () => {
      const body = new ReadableStream<Uint8Array>({
        start(c) {
          c.enqueue(new Uint8Array(bytes));
          if (whole) c.close();
        },
        pull(c) {
          c.error(new TypeError("network error"));
        },
      });
      return new Response(body, { status, headers });
    };
    const away = () => new Response(JSON.stringify({ error: "away", reason: "unreachable" }), { status: 502 });
    const rest = (bytes: number[], from: number, size: number) =>
      sends(bytes, { ETag: '"a"', "Content-Length": String(bytes.length), "Content-Range": `bytes ${from}-${size - 1}/${size}` }, 206, true);
    const start = sends([1, 2], { ETag: '"a"', "Content-Length": "5" });

    beforeEach(() => void vi.useFakeTimers());
    afterEach(() => void vi.useRealTimers());
    const soon = async <T,>(p: Promise<T>, ms = 60_000) => {
      const settled = p.then((v) => ({ v }), (e: unknown) => ({ e }));
      await vi.advanceTimersByTimeAsync(ms);
      return settled;
    };

    it("keeps its part and goes on when the PS4 answers again", async () => {
      const asked = answers(start, new TypeError("Failed to fetch"), away, rest([3, 4, 5], 2, 5));
      const waits: boolean[] = [];
      const seen: number[] = [];
      const got = downloadToPath("http://engine/file", "/out/a.bin", (n) => seen.push(n), undefined, (w) => waits.push(w));
      expect(await soon(got)).toEqual({ v: 5 });
      expect(disk.files["/out/a.bin"]).toEqual([1, 2, 3, 4, 5]);
      expect(asked.slice(1)).toEqual(Array(3).fill({ range: "bytes=2-", ifRange: '"a"' }));
      expect(waits).toEqual([true, false]);
      expect(seen).toEqual([2, 5]);
    });

    it("starts over when the PS4 has another file there now", async () => {
      answers(start, sends([9, 8, 7, 6, 5], { ETag: '"b"', "Content-Length": "5" }, 200, true));
      expect(await soon(get())).toEqual({ v: 5 });
      expect(disk.files["/out/a.bin"]).toEqual([9, 8, 7, 6, 5]);
    });

    it("gives up on a file that is never the same twice", async () => {
      const asked = answers(start);
      expect(await soon(get())).toMatchObject({ e: { reason: "file_keeps_changing" } });
      expect(asked).toHaveLength(5);
      expect(disk.files).toEqual({});
    });

    it("ends when the file is gone, when it is stopped, and after half an hour of silence", async () => {
      answers(start, () => new Response(JSON.stringify({ error: "gone", reason: "not_found" }), { status: 404 }));
      expect(await soon(get())).toMatchObject({ e: { reason: "not_found" } });
      expect(disk.files).toEqual({});

      answers(start, away);
      const stop = new AbortController();
      const got = downloadToPath("http://engine/file", "/out/a.bin", () => undefined, stop.signal);
      setTimeout(() => stop.abort(), 12_000);
      expect(await soon(got)).toMatchObject({ e: { name: "AbortError" } });
      expect(disk.files).toEqual({});

      answers(start, away);
      expect(await soon(get(), 31 * 60_000)).toMatchObject({ e: { reason: "unreachable" } });
      expect(disk.files).toEqual({});
    });

    it("does not go on in what the engine did not mark, as a folder's zip", async () => {
      const asked = answers(sends([1, 2], {}));
      expect(await soon(get())).toMatchObject({ e: { message: "network error" } });
      expect(asked).toHaveLength(1);
      expect(disk.files).toEqual({});
    });
  });
});
