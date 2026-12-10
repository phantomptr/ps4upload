// A payload playlist that is running: several payloads sent to one PS4 one after another, with a
// wait between them. It runs here, not in the Payloads screen, so it goes on when that screen is
// left, the way an upload does, and it is in Activity for as long as it runs: every place that
// lists what is running (Home, Activity, the bar at the bottom, the phone's pill) shows it with
// its Stop.
import { create } from "zustand";

import { setStopper, useActivity } from "./activity";

export interface PlaylistRun {
  /** The payloads, in the order sent. */
  paths: string[];
  /** The one being sent now (or waited after), from 0. */
  at: number;
}

/** The running playlist per PS4 address. */
export const usePlaylistRuns = create<{ runs: Record<string, PlaylistRun> }>(() => ({ runs: {} }));

/** What Stop does for each running playlist. */
const stops = new Map<string, () => void>();

/** Stops this PS4's playlist: nothing more is sent after the payload on its way now. */
export function stopPlaylist(addr: string): void {
  stops.get(addr)?.();
}

export interface PlaylistOptions {
  addr: string;
  paths: string[];
  gapMs: number;
  /** Sends one payload; false when it failed (the playlist ends there). */
  send: (path: string) => Promise<boolean>;
  /** The Activity entry's name. */
  label: string;
  /** Tests: the wait between two payloads. Resolves early when `cancel` is called. */
  wait?: (ms: number, onCancel: (cancel: () => void) => void) => Promise<void>;
}

const sleep: NonNullable<PlaylistOptions["wait"]> = (ms, onCancel) =>
  new Promise((done) => {
    const t = setTimeout(done, ms);
    onCancel(() => {
      clearTimeout(t);
      done();
    });
  });

/** Runs a playlist to its end, a failed send or Stop. How it ended, and how many were sent.
 *  One playlist per PS4: a second start while one runs does nothing (null). */
export async function runPlaylist(o: PlaylistOptions): Promise<{ outcome: "done" | "failed" | "stopped"; sent: number } | null> {
  if (stops.has(o.addr) || o.paths.length === 0) return null;
  let stopped = false;
  let cancelWait: (() => void) | null = null;
  stops.set(o.addr, () => {
    stopped = true;
    cancelWait?.();
  });
  const { start, finish } = useActivity.getState();
  const id = start("payload", o.label, { addr: o.addr });
  setStopper(id, () => stopPlaylist(o.addr));
  const setAt = (at: number) => usePlaylistRuns.setState((s) => ({ runs: { ...s.runs, [o.addr]: { paths: o.paths, at } } }));
  let sent = 0;
  let outcome: "done" | "failed" | "stopped" = "done";
  try {
    for (let i = 0; i < o.paths.length; i++) {
      if (stopped) break;
      setAt(i);
      let ok = false;
      try {
        ok = await o.send(o.paths[i]);
      } catch {
        ok = false;
      }
      if (!ok) {
        outcome = "failed";
        break;
      }
      sent++;
      if (stopped) break;
      if (i < o.paths.length - 1) {
        await (o.wait ?? sleep)(o.gapMs, (cancel) => (cancelWait = cancel));
        cancelWait = null;
      }
    }
    if (outcome === "done" && sent < o.paths.length) outcome = "stopped";
  } finally {
    stops.delete(o.addr);
    usePlaylistRuns.setState((s) => {
      const runs = { ...s.runs };
      delete runs[o.addr];
      return { runs };
    });
    finish(id, outcome);
  }
  return { outcome, sent };
}
