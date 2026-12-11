import { beforeEach, describe, expect, it } from "vitest";

import { stopActivity, useActivity } from "./activity";
import { runPlaylist, stopPlaylist, usePlaylistRuns } from "./payloadPlaylist";

const ADDR = "192.168.1.50";
const running = () => useActivity.getState().entries.filter((e) => e.outcome === "running");
const noWait = async () => {};
const steps = (...paths: string[]) => paths.map((path) => ({ path, sleepMs: 5 }));

describe("a payload playlist", () => {
  beforeEach(() => {
    useActivity.setState({ entries: [], stoppable: {} });
  });

  it("sends each payload in order and ends done", async () => {
    const sent: string[] = [];
    const r = await runPlaylist({ addr: ADDR, id: "p", steps: steps("a.elf", "b.elf", "c.elf"), label: "Playlist", wait: noWait, send: async (s) => (sent.push(s.path), null) });
    expect(sent).toEqual(["a.elf", "b.elf", "c.elf"]);
    expect(r).toMatchObject({ outcome: "done", sent: 3 });
    expect(usePlaylistRuns.getState().runs[ADDR]).toBeUndefined();
    expect(useActivity.getState().entries[0]).toMatchObject({ kind: "payload", label: "Playlist", outcome: "done", addr: ADDR });
  });

  it("is in Activity with a Stop while it runs, wherever the person is, and Stop ends it during the wait", async () => {
    const sent: string[] = [];
    let waiting: (() => void) | undefined;
    const atWait = new Promise<void>((r) => (waiting = r));
    const run = runPlaylist({
      addr: ADDR,
      id: "p",
      steps: steps("a.elf", "b.elf"),
      label: "Playlist",
      send: async (s) => (sent.push(s.path), null),
      // The real wait would hold the test a minute: it ends only when Stop cancels it.
      wait: (_ms, onCancel) =>
        new Promise((done) => {
          onCancel(done);
          waiting?.();
        }),
    });
    await atWait;
    expect(usePlaylistRuns.getState().runs[ADDR]).toMatchObject({ id: "p", paths: ["a.elf", "b.elf"], at: 0, until: expect.any(Number) });
    const [entry] = running();
    expect(entry).toMatchObject({ kind: "payload", label: "Playlist" });
    expect(useActivity.getState().stoppable[entry.id]).toBe(true);
    // Activity's own Stop button, not the Payloads screen's.
    stopActivity(entry.id);
    expect(await run).toMatchObject({ outcome: "stopped", sent: 1 });
    expect(sent).toEqual(["a.elf"]);
    expect(running()).toEqual([]);
    expect(useActivity.getState().entries[0].outcome).toBe("stopped");
  });

  it("ends at a payload that could not be sent", async () => {
    const sent: string[] = [];
    const r = await runPlaylist({ addr: ADDR, id: "p", steps: steps("a.elf", "b.elf", "c.elf"), label: "Playlist", wait: noWait, send: async (s) => (sent.push(s.path) < 2 ? null : "no room") });
    expect(sent).toEqual(["a.elf", "b.elf"]);
    expect(r).toMatchObject({ outcome: "failed", sent: 1, failures: [{ step: 1, error: "no room" }] });
    expect(useActivity.getState().entries[0].outcome).toBe("failed");
  });

  it("does not start a second one for the same PS4 while one runs", async () => {
    let release: (() => void) | undefined;
    const first = runPlaylist({ addr: ADDR, id: "p", steps: steps("a.elf"), label: "Playlist", wait: noWait, send: () => new Promise((r) => (release = () => r(null))) });
    expect(await runPlaylist({ addr: ADDR, id: "x", steps: steps("x.elf"), label: "Playlist", wait: noWait, send: async () => null })).toBeNull();
    stopPlaylist(ADDR);
    release?.();
    expect(await first).toMatchObject({ outcome: "done", sent: 1 });
  });

  it("goes on past one that could not be sent when it is asked to, and says which", async () => {
    const r = await runPlaylist({
      addr: ADDR,
      id: "p",
      steps: steps("a.elf", "b.elf", "c.elf"),
      continueOnFailure: true,
      label: "Playlist",
      wait: noWait,
      send: async (s) => (s.path === "b.elf" ? "not there" : null),
    });
    expect(r).toEqual({ id: "p", outcome: "failed", sent: 2, failures: [{ step: 1, error: "not there" }] });
    expect(usePlaylistRuns.getState().ended[ADDR]).toEqual(r);
  });
});
