import { beforeEach, describe, expect, it, vi } from "vitest";
import { pendingAsks } from "../layout/ConsoleAsks";
import { sortDevices } from "../components/DevicesSection";
import type { MeshDevice } from "../api/mesh";
import { meshFor, onMeshEvent, pollMesh, presenceItems, useMeshStore } from "./mesh";

let answer: { status: number; body: unknown };
let asked: URL[] = [];
beforeEach(() => {
  asked = [];
  useMeshStore.setState({ byAddr: {} });
  vi.stubGlobal("fetch", async (url: string) => {
    asked.push(new URL(url));
    return new Response(JSON.stringify(answer.body), { status: answer.status });
  });
});

const state = (over = {}) => ({ supported: true, rev: 1, ev: 1, now: 1, you: "me", settings: {}, devices: [], events: [], ...over });

describe("the devices of a PS4", () => {
  it("an older engine or helper: not supported, nothing shown", async () => {
    answer = { status: 404, body: { error: "no such route" } };
    await pollMesh("192.0.2.1");
    expect(meshFor("192.0.2.1").supported).toBe(false);
    answer = { status: 200, body: { supported: false } };
    await pollMesh("192.0.2.1");
    expect(meshFor("192.0.2.1")).toMatchObject({ supported: false, state: null });
  });

  it("says what others did, once, and not what was there before", async () => {
    const seen: string[] = [];
    const off = onMeshEvent((_a, e) => seen.push(`${e.kind}:${e.by}`));
    const A = "192.0.2.2";
    answer = { status: 200, body: state({ events: [{ seq: 1, kind: "joined", by: "old" }] }) };
    await pollMesh(A);
    expect(seen).toEqual([]);
    answer = { status: 200, body: state({ rev: 2, ev: 3, events: [{ seq: 2, kind: "restart", by: "x" }, { seq: 3, kind: "restart", by: "me" }] }) };
    await pollMesh(A);
    expect(asked[1].searchParams.get("ev")).toBe("1");
    answer = { status: 200, body: { supported: true, same: true } };
    await pollMesh(A);
    expect(seen).toEqual(["restart:x"]);
    // The helper restarted: its numbers start again.
    answer = { status: 200, body: state({ ev: 1, events: [{ seq: 1, kind: "joined", by: "y" }] }) };
    await pollMesh(A);
    expect(seen).toEqual(["restart:x", "joined:y"]);
    off();
  });

  it("a failed read keeps the list and says so", async () => {
    answer = { status: 200, body: state({ devices: [{ id: "a", name: "Mac" }] }) };
    await pollMesh("192.0.2.3");
    answer = { status: 502, body: { error: "x" } };
    await pollMesh("192.0.2.3");
    expect(meshFor("192.0.2.3").state?.devices).toHaveLength(1);
    expect(meshFor("192.0.2.3").error).toBeTruthy();
  });

  it("tells the others only this PS4's running work", () => {
    const e = (id: string, addr: string, outcome: "running" | "done") =>
      ({ id, kind: "upload", label: "Game.pkg", addr, outcome, startedAt: 1, endedAt: null, bytes: 1, totalBytes: 4 }) as const;
    expect(presenceItems([e("1", "A", "running"), e("2", "B", "running"), e("3", "A", "done")], "A")).toEqual([
      { kind: "upload", title: "Game.pkg", pct: 25 },
    ]);
  });
});

describe("devices asking to be let in", () => {
  const ask = (id: string, at: number) => ({ id, name: id, ip: "", at });
  const mesh = (asks: ReturnType<typeof ask>[], error: unknown = null) => ({
    supported: true, error, at: 1, state: { rev: 1, now: 1, you: "me", requireApproval: true, asks, devices: [], events: [], ev: 0 },
  });
  it("are listed oldest first, from lists that are current only", () => {
    const by = { a: mesh([ask("two", 2)]), b: mesh([ask("one", 1)]), c: mesh([ask("old", 0)], new Error("x")), gone: mesh([ask("not-saved", 0)]) };
    const saved = [{ addr: "a" }, { addr: "b" }, { addr: "c" }];
    expect(pendingAsks(by, saved, new Set(), () => "up").map((x) => x.ask.id)).toEqual(["one", "two"]);
    expect(pendingAsks(by, saved, new Set(["b:one"]), () => "up").map((x) => x.ask.id)).toEqual(["two"]);
    expect(pendingAsks(by, saved, new Set(), () => "down")).toEqual([]);
  });
});

describe("the order of devices", () => {
  it("this one, the connected, the others, the blocked", () => {
    const d = (id: string, over: Partial<MeshDevice> = {}) => ({ id, name: id, nick: "", kind: "", os: "", app: "", first: 0, last: 0, ip: "", online: false, blocked: false, activity: [], ...over });
    expect(sortDevices([d("blocked", { blocked: true }), d("away"), d("on", { online: true }), d("me")], "me").map((x) => x.id)).toEqual(["me", "on", "away", "blocked"]);
  });
});
