import { beforeEach, expect, it, vi } from "vitest";
import type { MatchSave } from "../api/consoleMatch";

const ps4 = vi.hoisted(() => ({ sent: [] as string[], go: [] as (() => void)[], bad: "", listed: true }));
vi.mock("../api/consoleMatch", () => ({
  copyMissingSave: async (_from: string, _to: string, s: MatchSave) => {
    ps4.sent.push(s.titleId);
    await new Promise<void>((r) => ps4.go.push(r));
    if (s.titleId === ps4.bad) throw new Error("no room");
    return ["t1"];
  },
}));
vi.mock("../api/engine", async (orig) => ({
  ...(await orig<typeof import("../api/engine")>()),
  listTransfers: async () => (ps4.listed ? [{ id: "t1", state: "done" }] : []),
}));

import { clearSaveCopy, copySaves, saveCopyKey, stopSaveCopy, useSaveCopyRuns } from "./saveCopyRun";

const save = (titleId: string) => ({ save: { titleId, user: "1" } as MatchSave, name: `Game ${titleId}` });
const run = () => useSaveCopyRuns.getState().byPair[saveCopyKey("a", "b")];
/** Lets the save being copied end. */
const next = async (n: number) => {
  await vi.waitFor(() => expect(ps4.go.length).toBe(n));
  ps4.go[n - 1]();
};

beforeEach(() => {
  useSaveCopyRuns.setState({ byPair: {} });
  Object.assign(ps4, { sent: [], go: [], bad: "", listed: true });
});

it("goes on with nobody looking, says what failed, and is forgotten when asked", async () => {
  ps4.bad = "B";
  const all = copySaves("a", "b", [save("A"), save("B"), save("C")]);
  void copySaves("a", "b", [save("X")]); // one at a time between the two
  clearSaveCopy("a", "b"); // not while it goes
  for (const n of [1, 2, 3]) await next(n);
  await all;
  expect(ps4.sent).toEqual(["A", "B", "C"]);
  expect(run()).toMatchObject({ done: 3, total: 3, copied: ["A/1", "C/1"], over: true });
  expect(run().failed.map((f) => [f.key, f.name])).toEqual([["B/1", "Game B"]]);
  clearSaveCopy("a", "b");
  expect(run()).toBeUndefined();
});

it("stops after the save it is at", async () => {
  const all = copySaves("a", "b", [save("A"), save("B")]);
  await vi.waitFor(() => expect(ps4.go.length).toBe(1));
  stopSaveCopy("a", "b");
  await next(1);
  await all;
  expect(ps4.sent).toEqual(["A"]);
  expect(run()).toMatchObject({ done: 1, copied: ["A/1"], over: true });
});

it("a save whose uploads the engine no longer lists is not said to be copied", async () => {
  ps4.listed = false; // started again in between
  const all = copySaves("a", "b", [save("A")]);
  await next(1);
  await all;
  expect(run()).toMatchObject({ done: 1, copied: [], over: true });
  expect(run().failed).toMatchObject([{ key: "A/1", why: "The app's engine stopped answering, so how this ended is not known." }]);
});
