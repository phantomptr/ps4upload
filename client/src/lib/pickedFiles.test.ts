import { afterEach, describe, expect, it, vi } from "vitest";
import type { Transfer } from "../api/engine";
import {
  fileUrlToPath,
  installCopiesNeeded,
  isInboxCopy,
  isPhoneCopy,
  isPickedCopy,
  pickedKind,
  problemOf,
  releaseAfterTransfer,
  releaseCopy,
  resetPickedForTests,
  toLocalPaths,
  transferReleases,
  usePickedFiles,
  watchInstallCopies,
  type Deps,
} from "./pickedFiles";

type Call = { cmd: string; args: Record<string, unknown> };

/** A fake app: `picked_stage` answers from `stage` (or throws its Error), progress events are
 *  sent to whoever listens. */
function fakeDeps(stage: (uri: string, job: string) => unknown = () => ({})) {
  const calls: Call[] = [];
  let listener: ((p: unknown) => void) | null = null;
  const deps: Deps = {
    invoke: async <T,>(cmd: string, args: Record<string, unknown>) => {
      calls.push({ cmd, args });
      if (cmd === "picked_stage") {
        const r = stage(String(args.uri), String(args.job));
        if (r instanceof Error) throw r;
        if (typeof r === "string") throw r;
        return r as T;
      }
      return undefined as T;
    },
    listen: async <T,>(_event: string, cb: (p: T) => void) => {
      listener = cb as (p: unknown) => void;
      return () => {
        listener = null;
      };
    },
  };
  return { deps, calls, emit: (p: unknown) => listener?.(p) };
}

afterEach(() => {
  resetPickedForTests();
  vi.useRealTimers();
});

describe("what the file window gave", () => {
  it("tells addresses from paths", () => {
    expect(pickedKind("content://com.android.providers/document/1")).toBe("content");
    expect(pickedKind("file:///private/var/tmp/app-Inbox/a.pkg")).toBe("fileUrl");
    expect(pickedKind("/Users/me/a.pkg")).toBe("path");
    expect(pickedKind("C:\\Games\\a.pkg")).toBe("path");
  });

  it("turns a file address into a path", () => {
    expect(fileUrlToPath("file:///var/tmp/x-Inbox/My%20Game.pkg")).toBe("/var/tmp/x-Inbox/My Game.pkg");
    expect(fileUrlToPath("/plain/path")).toBe("/plain/path");
  });

  it("knows the iOS copies", () => {
    expect(isInboxCopy("/private/var/mobile/tmp/com.x-Inbox/a.pkg")).toBe(true);
    expect(isInboxCopy("/private/var/mobile/tmp/a.pkg")).toBe(false);
  });

  it("reads the app's error text", () => {
    expect(problemOf("no_room: No space left on device")).toEqual({
      key: "picked_no_room",
      error: "No space left on device",
    });
    expect(problemOf(new Error("copy_failed: broken pipe"))).toEqual({ key: "picked_failed", error: "broken pipe" });
  });
});

describe("toLocalPaths", () => {
  it("leaves a computer's paths alone and asks the app nothing", async () => {
    const { deps, calls } = fakeDeps();
    expect(await toLocalPaths(["/a.pkg", "C:\\b.pkg"], {}, deps)).toEqual(["/a.pkg", "C:\\b.pkg"]);
    expect(calls).toEqual([]);
  });

  it("copies each Android file and remembers the copy", async () => {
    const { deps, calls, emit } = fakeDeps((uri, job) => {
      emit({ job, name: "Game.pkg", done: 5, total: 10 });
      expect(usePickedFiles.getState().preparing).toMatchObject({ name: "Game.pkg", done: 5, total: 10, count: 2 });
      return { path: `/cache/picked/${job}/${uri.endsWith("1") ? "Game.pkg" : "Other.pkg"}`, name: "x", size: 10, skipped: false };
    });
    const out = await toLocalPaths(["content://p/doc/1", "content://p/doc/2"], { accept: ["pkg"] }, deps);
    expect(out).toHaveLength(2);
    expect(out[0]).toMatch(/\/Game\.pkg$/);
    expect(out.every(isPhoneCopy)).toBe(true);
    const stages = calls.filter((c) => c.cmd === "picked_stage");
    expect(stages.map((c) => c.args.accept)).toEqual([["pkg"], ["pkg"]]);
    expect(new Set(stages.map((c) => c.args.job)).size).toBe(2);
    expect(usePickedFiles.getState().preparing).toBeNull();
  });

  it("gives a skipped file's name, which is no path", async () => {
    const { deps } = fakeDeps(() => ({ path: "", name: "notes.txt", size: 3, skipped: true }));
    expect(await toLocalPaths(["content://p/doc/9"], { accept: ["pkg"] }, deps)).toEqual(["notes.txt"]);
    expect(isPhoneCopy("notes.txt")).toBe(false);
  });

  it("decodes iOS addresses and remembers the Inbox copies", async () => {
    const { deps, calls } = fakeDeps();
    const out = await toLocalPaths(["file:///tmp/app-Inbox/a%20b.elf"], {}, deps);
    expect(out).toEqual(["/tmp/app-Inbox/a b.elf"]);
    expect(isPhoneCopy("/tmp/app-Inbox/a b.elf")).toBe(true);
    expect(calls).toEqual([]);
  });

  it("says why a copy failed and carries on with the rest", async () => {
    const { deps } = fakeDeps((uri) =>
      uri.endsWith("1") ? "no_room: full" : { path: "/c/picked/j/b.pkg", name: "b.pkg", size: 1, skipped: false },
    );
    expect(await toLocalPaths(["content://p/1", "content://p/2"], {}, deps)).toEqual(["/c/picked/j/b.pkg"]);
    expect(usePickedFiles.getState().problem).toEqual({ key: "picked_no_room", error: "full" });
  });

  it("stops the rest once a copy was stopped", async () => {
    const { deps, calls } = fakeDeps(() => "cancelled");
    expect(await toLocalPaths(["content://p/1", "content://p/2"], {}, deps)).toEqual([]);
    expect(calls.filter((c) => c.cmd === "picked_stage")).toHaveLength(1);
    expect(usePickedFiles.getState().problem).toBeNull();
  });
});

describe("removing copies", () => {
  async function copyOf(name: string, deps: Deps): Promise<string> {
    const [p] = await toLocalPaths([`content://p/${name}`], {}, {
      ...deps,
      invoke: async <T,>(cmd: string, args: Record<string, unknown>) =>
        cmd === "picked_stage"
          ? ({ path: `/c/picked/${name}/${name}`, name, size: 1, skipped: false } as T)
          : deps.invoke<T>(cmd, args),
    });
    return p;
  }

  it("removes a copy once, and never a path that is not one", async () => {
    const { deps, calls } = fakeDeps();
    const p = await copyOf("a.elf", deps);
    releaseCopy(p, deps);
    releaseCopy(p, deps);
    releaseCopy("/Users/me/a.elf", deps);
    expect(calls.filter((c) => c.cmd === "picked_release")).toEqual([{ cmd: "picked_release", args: { path: p } }]);
  });

  it("keeps an upload's copy until it is done, cancelled or gone; a failed one stays", () => {
    expect(transferReleases({ state: "running" })).toBe(false);
    expect(transferReleases({ state: "queued" })).toBe(false);
    expect(transferReleases({ state: "failed" })).toBe(false);
    expect(transferReleases({ state: "done" })).toBe(true);
    expect(transferReleases({ state: "cancelled" })).toBe(true);
    expect(transferReleases(undefined)).toBe(true);
  });

  it("follows the upload and removes its copy when it is done", async () => {
    vi.useFakeTimers();
    const { deps, calls } = fakeDeps();
    const p = await copyOf("g.pkg", deps);
    let state: Transfer["state"] = "running";
    const list = async () => [{ id: "t1", state } as Transfer];
    releaseAfterTransfer("t1", p, list, deps);
    await vi.advanceTimersByTimeAsync(3000);
    expect(isPhoneCopy(p)).toBe(true);
    state = "done";
    await vi.advanceTimersByTimeAsync(3000);
    expect(isPhoneCopy(p)).toBe(false);
    expect(calls.some((c) => c.cmd === "picked_release")).toBe(true);
  });

  it("still knows a copy after the app was closed and opened again, in the phone app only", () => {
    // What the engine's queue kept over the restart; this page never made it.
    const kept = "/data/user/0/com.phantomptr.ps4upload/cache/picked/abc-1/Game.pkg";
    const inbox = "/private/var/mobile/tmp/com.phantomptr.ps4upload-Inbox/Game.pkg";
    expect(isPhoneCopy(kept)).toBe(false);
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    vi.stubGlobal("navigator", { userAgent: "Mozilla/5.0 (Linux; Android 15; Pixel 9)", maxTouchPoints: 5 });
    try {
      expect(isPhoneCopy(kept)).toBe(true);
      expect(isPhoneCopy(inbox)).toBe(true);
      // On the PS4, a link, a saved source, or elsewhere on the phone: not copies.
      expect(isPickedCopy(kept)).toBe(true);
      expect(isPhoneCopy("/data/pkg/Game.pkg")).toBe(false);
      expect(isPhoneCopy("/sdcard/Download/Game.pkg")).toBe(false);
      const { deps, calls } = fakeDeps();
      let cb: ((s: { items: never[] }) => void) | null = null;
      watchInstallCopies((f) => {
        cb = f as never;
        return () => {};
      }, deps);
      const push = (items: { path: string; state: string }[]) => cb?.({ items: items as never[] });
      push([{ path: kept, state: "waiting" }]);
      expect(calls).toEqual([]);
      push([{ path: kept, state: "done" }]);
      expect(calls).toEqual([{ cmd: "picked_release", args: { path: kept } }]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("does not follow a computer's path", () => {
    const list = vi.fn(async () => [] as Transfer[]);
    releaseAfterTransfer("t1", "/Users/me/a.pkg", list);
    expect(list).not.toHaveBeenCalled();
  });

  it("keeps an install's copy until it is installed or off the list", async () => {
    const { deps, calls } = fakeDeps();
    const a = await copyOf("a.pkg", deps);
    const b = await copyOf("b.pkg", deps);
    const isCopy = (p: string) => p === a || p === b;
    expect(
      installCopiesNeeded(
        [
          { path: a, state: "installing" },
          { path: b, state: "done" },
          { path: "/data/pkg/c.pkg", state: "waiting" },
        ],
        isCopy,
      ),
    ).toEqual(new Set([a]));

    let cb: ((s: { items: never[] }) => void) | null = null;
    watchInstallCopies((f) => {
      cb = f as never;
      return () => {};
    }, deps);
    const push = (items: { path: string; state: string }[]) => cb?.({ items: items as never[] });
    push([{ path: a, state: "installing" }, { path: b, state: "failed" }]);
    expect(calls.filter((c) => c.cmd === "picked_release")).toEqual([]);
    push([{ path: a, state: "done" }, { path: b, state: "failed" }]);
    push([]);
    expect(calls.filter((c) => c.cmd === "picked_release").map((c) => c.args.path)).toEqual([a, b]);
  });
});
