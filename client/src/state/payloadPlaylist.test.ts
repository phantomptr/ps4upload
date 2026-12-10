import { beforeEach, describe, expect, it } from "vitest";

import { stopActivity, useActivity } from "./activity";
import { runPlaylist, stopPlaylist, usePlaylistRuns } from "./payloadPlaylist";

const ADDR = "192.168.1.50";
const running = () => useActivity.getState().entries.filter((e) => e.outcome === "running");
const noWait = async () => {};

describe("a payload playlist", () => {
  beforeEach(() => {
    useActivity.setState({ entries: [], stoppable: {} });
  });

  it("sends each payload in order and ends done", async () => {
    const sent: string[] = [];
    const r = await runPlaylist({ addr: ADDR, paths: ["a.elf", "b.elf", "c.elf"], gapMs: 5, label: "Playlist", wait: noWait, send: async (p) => !!sent.push(p) });
    expect(sent).toEqual(["a.elf", "b.elf", "c.elf"]);
    expect(r).toEqual({ outcome: "done", sent: 3 });
    expect(usePlaylistRuns.getState().runs[ADDR]).toBeUndefined();
    expect(useActivity.getState().entries[0]).toMatchObject({ kind: "payload", label: "Playlist", outcome: "done", addr: ADDR });
  });

  it("is in Activity with a Stop while it runs, wherever the person is, and Stop ends it during the wait", async () => {
    const sent: string[] = [];
    let waiting: (() => void) | undefined;
    const atWait = new Promise<void>((r) => (waiting = r));
    const run = runPlaylist({
      addr: ADDR,
      paths: ["a.elf", "b.elf"],
      gapMs: 60_000,
      label: "Playlist",
      send: async (p) => !!sent.push(p),
      // The real wait would hold the test a minute: it ends only when Stop cancels it.
      wait: (_ms, onCancel) =>
        new Promise((done) => {
          onCancel(done);
          waiting?.();
        }),
    });
    await atWait;
    expect(usePlaylistRuns.getState().runs[ADDR]).toEqual({ paths: ["a.elf", "b.elf"], at: 0 });
    const [entry] = running();
    expect(entry).toMatchObject({ kind: "payload", label: "Playlist" });
    expect(useActivity.getState().stoppable[entry.id]).toBe(true);
    // Activity's own Stop button, not the Payloads screen's.
    stopActivity(entry.id);
    expect(await run).toEqual({ outcome: "stopped", sent: 1 });
    expect(sent).toEqual(["a.elf"]);
    expect(running()).toEqual([]);
    expect(useActivity.getState().entries[0].outcome).toBe("stopped");
  });

  it("ends at a payload that could not be sent", async () => {
    const sent: string[] = [];
    const r = await runPlaylist({ addr: ADDR, paths: ["a.elf", "b.elf", "c.elf"], gapMs: 5, label: "Playlist", wait: noWait, send: async (p) => sent.push(p) < 2 });
    expect(sent).toEqual(["a.elf", "b.elf"]);
    expect(r).toEqual({ outcome: "failed", sent: 1 });
    expect(useActivity.getState().entries[0].outcome).toBe("failed");
  });

  it("does not start a second one for the same PS4 while one runs", async () => {
    let release: (() => void) | undefined;
    const first = runPlaylist({ addr: ADDR, paths: ["a.elf"], gapMs: 5, label: "Playlist", wait: noWait, send: () => new Promise((r) => (release = () => r(true))) });
    expect(await runPlaylist({ addr: ADDR, paths: ["x.elf"], gapMs: 5, label: "Playlist", wait: noWait, send: async () => true })).toBeNull();
    stopPlaylist(ADDR);
    release?.();
    expect(await first).toEqual({ outcome: "done", sent: 1 });
  });
});
