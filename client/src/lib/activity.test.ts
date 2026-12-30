import { describe, expect, it } from "vitest";
import type { Transfer } from "../api/engine";
import { MAX_ENTRIES, addEntry, loadEntries, matches, transfersOutcome, type ActivityEntry } from "./activity";

const entry = (id: string, over: Partial<ActivityEntry> = {}): ActivityEntry => ({
  id,
  kind: "upload",
  label: id,
  startedAt: 1,
  endedAt: 2,
  outcome: "done",
  ...over,
});

const t = (id: string, state: Transfer["state"], done = 0, total = 0, error?: string): Transfer => ({
  id,
  addr: "a",
  src: `/s/${id}`,
  dest: "/data",
  state,
  bytesDone: done,
  bytesTotal: total,
  filesDone: 0,
  filesTotal: 0,
  speedBps: 0,
  error,
});

describe("loadEntries", () => {
  it("drops what it cannot read", () => {
    expect(loadEntries(null, 0)).toEqual([]);
    expect(loadEntries("not json", 0)).toEqual([]);
    expect(loadEntries('{"a":1}', 0)).toEqual([]);
    const raw = JSON.stringify([entry("1"), { id: 2 }, { ...entry("3"), kind: "nope" }, null]);
    expect(loadEntries(raw, 0).map((e) => e.id)).toEqual(["1"]);
  });

  it("a job running when the app closed ended then, unless it follows engine uploads", () => {
    const raw = JSON.stringify([
      entry("1", { outcome: "running", endedAt: null }),
      entry("2", { outcome: "running", endedAt: null, transfers: ["t1"] }),
      entry("3", { kind: "make_package", outcome: "running", endedAt: null, build: "pkg-1" }),
    ]);
    const [a, b, c] = loadEntries(raw, 99);
    expect(a).toMatchObject({ outcome: "stopped", endedAt: 99, errorKey: "activity_ended_app_closed" });
    expect(b).toMatchObject({ outcome: "running", endedAt: null });
    // A package build goes on in the engine: it is followed again.
    expect(c).toMatchObject({ outcome: "running", build: "pkg-1" });
  });

  it("keeps at most MAX_ENTRIES", () => {
    const raw = JSON.stringify(Array.from({ length: MAX_ENTRIES + 5 }, (_, i) => entry(String(i))));
    expect(loadEntries(raw, 0)).toHaveLength(MAX_ENTRIES);
  });
});

describe("addEntry", () => {
  it("adds on top and drops the oldest finished ones past the limit, never a running one", () => {
    let list: ActivityEntry[] = [entry("old-running", { outcome: "running", endedAt: null })];
    for (let i = 0; i < MAX_ENTRIES; i++) list = addEntry(list, entry(`e${i}`));
    expect(list).toHaveLength(MAX_ENTRIES);
    expect(list[0].id).toBe(`e${MAX_ENTRIES - 1}`);
    expect(list.some((e) => e.id === "old-running")).toBe(true);
    expect(list.some((e) => e.id === "e0")).toBe(false);
  });
});

describe("matches", () => {
  it("groups kinds and filters by result", () => {
    expect(matches(entry("1", { kind: "install_file" }), "install", "all")).toBe(true);
    expect(matches(entry("1", { kind: "payload" }), "send", "all")).toBe(true);
    expect(matches(entry("1", { kind: "make_package" }), "packages", "all")).toBe(true);
    expect(matches(entry("1", { kind: "helper" }), "upload", "all")).toBe(false);
    // An archive extracted on the way is an upload.
    expect(matches(entry("1", { kind: "extract" }), "upload", "all")).toBe(true);
    expect(matches(entry("1", { outcome: "failed" }), "all", "failed")).toBe(true);
    expect(matches(entry("1", { outcome: "failed" }), "all", "done")).toBe(false);
  });
});

describe("transfersOutcome", () => {
  it("runs while any runs, and adds up the bytes", () => {
    const r = transfersOutcome(["a", "b"], [t("a", "done", 5, 5), t("b", "running", 1, 10)]);
    expect(r).toMatchObject({ outcome: "running", bytes: 6, totalBytes: 15 });
  });

  it("paused while all that is open waits for a Resume", () => {
    expect(transfersOutcome(["a", "b"], [t("a", "done"), t("b", "paused")])).toMatchObject({ outcome: "running", paused: true });
    expect(transfersOutcome(["a", "b"], [t("a", "queued"), t("b", "paused")]).paused).toBe(false);
    expect(transfersOutcome(["a"], [t("a", "done")]).paused).toBe(false);
  });

  it("done only when every one is done", () => {
    expect(transfersOutcome(["a"], [t("a", "done", 5, 5)]).outcome).toBe("done");
    expect(transfersOutcome(["a", "b"], [t("a", "done"), t("b", "failed", 0, 0, "boom")])).toMatchObject({
      outcome: "failed",
      error: "boom",
    });
    expect(transfersOutcome(["a"], [t("a", "cancelled")]).outcome).toBe("stopped");
    // The engine forgot it (restarted).
    expect(transfersOutcome(["gone"], []).outcome).toBe("stopped");
  });
});
