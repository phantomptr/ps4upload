import { describe, expect, it, vi } from "vitest";
import { EngineError } from "../api/engine";
import { NoRoomError, relPathOf, SendCancelled, stageGroups, type StageDeps } from "./browserUpload";

const file = (path: string, size = 1): File => {
  const f = new File(["x".repeat(size)], path.split("/").pop()!);
  if (path.includes("/")) Object.defineProperty(f, "webkitRelativePath", { value: path });
  return f;
};

/** The engine's staging area. `failOn` a file's name; `stop` is pressed when `cancelOn` comes. */
function engine(how: { failOn?: string; cancelOn?: string; stop?: AbortController; room?: number } = {}) {
  let made = 0;
  const sent: string[] = [];
  const removed: string[] = [];
  const deps: StageDeps = {
    send: async (f, query, onBytes) => {
      const q = new URLSearchParams(query);
      const total = q.get("total_bytes");
      if (total !== null) {
        if (Number(total) > (how.room ?? Infinity)) throw new NoRoomError("full", Number(total), how.room!);
        sent.push(`size ${total}`);
        return { upload_id: `u${made++}`, files: [], root: null };
      }
      if (!f) throw new Error("no file");
      if (f.name === how.failOn) throw new EngineError("unreachable", "gone");
      if (f.name === how.cancelOn) {
        how.stop!.abort();
        throw new SendCancelled("cancelled");
      }
      onBytes(f.size + 200);
      const id = q.get("upload_id") ?? `u${made++}`;
      const rel = q.get("relpath");
      sent.push(`${id}/${rel ?? f.name}`);
      return { upload_id: id, files: [{ path: `/up/${id}/${rel ?? f.name}` }], root: rel ? `/up/${id}/${rel.split("/")[0]}` : null };
    },
    remove: async (id) => void removed.push(id),
  };
  return { deps, sent, removed };
}

const mix = () => [[file("a.part1.rar", 3), file("a.part2.rar", 3)], [file("Done/a.bin", 2)], [file("Half/b.bin"), file("Half/sub/bad.bin")]];

describe("sending files to the engine", () => {
  it("says the size of everything first, then each file with its place", async () => {
    const e = engine();
    const seen: number[] = [];
    const r = await stageGroups(mix(), { onProgress: (n) => seen.push(n) }, e.deps);
    expect(r).toEqual({ paths: ["/up/u0/a.part1.rar", "/up/u0/a.part2.rar", "/up/u1/Done", "/up/u2/Half"], error: null });
    // Loose files side by side: the parts of an archive are looked for there.
    expect(e.sent).toEqual(["size 10", "u0/a.part1.rar", "u0/a.part2.rar", "u1/Done/a.bin", "u2/Half/b.bin", "u2/Half/sub/bad.bin"]);
    expect(seen.every((n, i) => n <= 1 && (i === 0 || n >= seen[i - 1]))).toBe(true);
    expect(seen[seen.length - 1]).toBe(1);
    expect(e.removed).toEqual([]);
  });

  it("sends nothing to an engine without the room", async () => {
    const e = engine({ room: 5 });
    const r = await stageGroups(mix(), { keepWhole: "always" }, e.deps);
    expect(r.error).toMatchObject({ need: 10, free: 5 });
    expect([r.paths, e.sent, e.removed]).toEqual([[], [], []]);
  });

  it("keeps what arrived whole and removes the folder in the making, on a failure and a cancel", async () => {
    for (const how of ["fail", "cancel"]) {
      const stop = new AbortController();
      const e = engine(how === "fail" ? { failOn: "bad.bin" } : { cancelOn: "bad.bin", stop });
      const r = await stageGroups(mix(), { keepWhole: "always", signal: stop.signal }, e.deps);
      expect(r.paths).toEqual(["/up/u0/a.part1.rar", "/up/u0/a.part2.rar", "/up/u1/Done"]);
      expect(r.error instanceof SendCancelled).toBe(how === "cancel");
      expect(e.removed).toEqual(["u2"]);
    }
  });

  it("keeps the loose files before the one that failed, and nothing when there were none", async () => {
    const e = engine({ failOn: "a.part2.rar" });
    expect((await stageGroups(mix(), { keepWhole: "always" }, e.deps)).paths).toEqual(["/up/u0/a.part1.rar"]);
    expect(e.removed).toEqual([]);
    const none = engine({ failOn: "a.part1.rar" });
    expect((await stageGroups(mix(), { keepWhole: "always" }, none.deps)).paths).toEqual([]);
    expect(none.removed).toEqual(["u0"]);
  });

  it("on_failure: a failure keeps what arrived whole, a cancel nothing", async () => {
    const fails = engine({ failOn: "bad.bin" });
    expect((await stageGroups(mix(), { keepWhole: "on_failure" }, fails.deps)).paths).toHaveLength(3);
    expect(fails.removed).toEqual(["u2"]);
    const stop = new AbortController();
    const stopped = engine({ cancelOn: "bad.bin", stop });
    const r = await stageGroups(mix(), { keepWhole: "on_failure", signal: stop.signal }, stopped.deps);
    expect(r.paths).toEqual([]);
    expect(stopped.removed).toEqual(["u0", "u1", "u2"]);
  });

  it("is all or nothing when asked for no part of it", async () => {
    const e = engine({ failOn: "bad.bin" });
    const r = await stageGroups(mix(), {}, e.deps);
    expect(r.paths).toEqual([]);
    expect(e.removed).toEqual(["u0", "u1", "u2"]);
  });

  it("gives a second file of the same name a place of its own", async () => {
    const e = engine();
    const r = await stageGroups([[file("a.pkg"), file("A.PKG"), file("b.pkg")]], {}, e.deps);
    expect(r.paths).toEqual(["/up/u0/a.pkg", "/up/u1/A.PKG", "/up/u1/b.pkg"]);
  });

  it("a cancel before the start sends nothing", async () => {
    const stop = new AbortController();
    stop.abort();
    const e = engine();
    const send = vi.spyOn(e.deps, "send");
    expect((await stageGroups([[file("a")]], { signal: stop.signal }, e.deps)).error).toBeInstanceOf(SendCancelled);
    expect(send).not.toHaveBeenCalled();
    expect(relPathOf(file("a"))).toBe("");
  });
});
