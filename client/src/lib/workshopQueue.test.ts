import { describe, expect, it } from "vitest";
import { isQueued, moved, nameOf, parseQueue, withoutFinished, type QueueGame } from "./workshopQueue";

const g = (id: string, over: Partial<QueueGame> = {}): QueueGame => ({
  id,
  source: `/games/${id}.pkg`,
  make: "pkg",
  outputDir: "",
  gentle: false,
  installOn: "",
  status: "pending",
  ...over,
});

describe("the Workshop's queue", () => {
  it("comes back as it was kept", () => {
    const kept = [g("a"), g("b", { status: "running", buildId: "pkg-1", update: "/u.pkg", make: "folder", installOn: "192.0.2.10" })];
    expect(parseQueue(JSON.stringify(kept))).toEqual(kept);
    expect(parseQueue("nonsense")).toEqual([]);
    expect(parseQueue(JSON.stringify([{ id: "x" }, null, 3]))).toEqual([]);
  });
  it("waits again when the app closed before a build started", () => {
    expect(parseQueue(JSON.stringify([g("a", { status: "running" })]))[0].status).toBe("pending");
  });
  it("takes a game once", () => {
    const q = [g("a"), g("b", { status: "done" })];
    expect(isQueued(q, "/games/a.pkg")).toBe(true);
    expect(isQueued(q, "/games/a.pkg", "/u.pkg")).toBe(false);
    expect(isQueued(q, "/games/b.pkg")).toBe(false);
  });
  it("moves, and clears what ended", () => {
    const q = [g("a", { status: "failed" }), g("b"), g("c")];
    expect(moved(q, "c", -1).map((i) => i.id)).toEqual(["a", "c", "b"]);
    expect(moved(q, "a", -1).map((i) => i.id)).toEqual(["a", "b", "c"]);
    expect(withoutFinished(q).map((i) => i.id)).toEqual(["b", "c"]);
  });
  it("names a game by its file or folder", () => {
    expect(nameOf("/games/CUSA00001-app/")).toBe("CUSA00001-app");
    expect(nameOf("C:\\games\\x.pkg")).toBe("x.pkg");
  });
});
