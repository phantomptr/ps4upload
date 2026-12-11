// A payload playlist that is running: several payloads sent to one PS4 one after another, with a
// wait between them. It runs here, not in the Payloads screen, so it goes on when that screen is
// left, the way an upload does, and it is in Activity for as long as it runs: every place that
// lists what is running (Home, Activity, the bar at the bottom, the phone's pill) shows it with
// its Stop.
import { create } from "zustand";

import type { PlaylistStep } from "../lib/playlists";
import { setStopper, useActivity } from "./activity";

export interface PlaylistRun {
  /** Which playlist (lib/playlists). */
  id: string;
  /** The payloads, in the order sent. */
  paths: string[];
  /** The one being sent now (or waited after), from 0. */
  at: number;
  /** While it waits before the next one: until when (ms since the epoch). */
  until?: number;
}

/** How a PS4's last playlist ended, until the next one or until it is put away. */
export interface PlaylistEnd {
  id: string;
  outcome: "done" | "failed" | "stopped";
  sent: number;
  failures: { step: number; error: string }[];
}

/** The running playlist per PS4 address, and how the last one ended. */
export const usePlaylistRuns = create<{ runs: Record<string, PlaylistRun>; ended: Record<string, PlaylistEnd> }>(() => ({
  runs: {},
  ended: {},
}));

/** What Stop does for each running playlist. */
const stops = new Map<string, () => void>();

/** Stops this PS4's playlist: nothing more is sent after the payload on its way now. */
export function stopPlaylist(addr: string): void {
  stops.get(addr)?.();
}

export interface PlaylistOptions {
  addr: string;
  /** Which playlist (lib/playlists). */
  id: string;
  steps: readonly PlaylistStep[];
  /** Go on past a payload that could not be sent. */
  continueOnFailure?: boolean;
  /** Sends one payload; the reason when it could not be. */
  send: (step: PlaylistStep) => Promise<string | null>;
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
export async function runPlaylist(o: PlaylistOptions): Promise<PlaylistEnd | null> {
  if (stops.has(o.addr) || o.steps.length === 0) return null;
  let stopped = false;
  let cancelWait: (() => void) | null = null;
  stops.set(o.addr, () => {
    stopped = true;
    cancelWait?.();
  });
  const { start, finish } = useActivity.getState();
  const activity = start("payload", o.label, { addr: o.addr });
  setStopper(activity, () => stopPlaylist(o.addr));
  const paths = o.steps.map((s) => s.path);
  const setAt = (at: number, until?: number) =>
    usePlaylistRuns.setState((s) => ({ runs: { ...s.runs, [o.addr]: { id: o.id, paths, at, ...(until ? { until } : {}) } } }));
  const failures: PlaylistEnd["failures"] = [];
  let sent = 0;
  let cut = false;
  try {
    for (let i = 0; i < o.steps.length && !stopped; i++) {
      const step = o.steps[i];
      setAt(i);
      let error: string | null;
      try {
        error = await o.send(step);
      } catch (e) {
        error = e instanceof Error ? e.message : String(e);
      }
      if (error === null) sent++;
      else {
        failures.push({ step: i, error });
        if (!o.continueOnFailure) {
          cut = true;
          break;
        }
      }
      if (!stopped && step.sleepMs > 0 && i < o.steps.length - 1) {
        setAt(i, Date.now() + step.sleepMs);
        await (o.wait ?? sleep)(step.sleepMs, (cancel) => (cancelWait = cancel));
        cancelWait = null;
      }
    }
  } finally {
    stops.delete(o.addr);
    const ended: PlaylistEnd = {
      id: o.id,
      // Stopped with nothing left to send is done.
      outcome: cut ? "failed" : sent + failures.length < o.steps.length ? "stopped" : failures.length ? "failed" : "done",
      sent,
      failures,
    };
    usePlaylistRuns.setState((s) => {
      const runs = { ...s.runs };
      delete runs[o.addr];
      return { runs, ended: { ...s.ended, [o.addr]: ended } };
    });
    finish(activity, ended.outcome, failures.length ? { error: failures[0].error } : undefined);
  }
  return usePlaylistRuns.getState().ended[o.addr];
}

/** Puts away how a PS4's last playlist ended. */
export function dismissPlaylistEnd(addr: string): void {
  usePlaylistRuns.setState((s) => {
    const ended = { ...s.ended };
    delete ended[addr];
    return { ended };
  });
}
