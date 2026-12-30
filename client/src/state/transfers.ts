/**
 * The transfer list: the engine's `GET /api/transfers` polled while a screen shows it, plus the
 * cancel/retry presses in flight. `transfersReducer` is pure (state/transfers.test.ts).
 */
import { useEffect, useReducer, useCallback } from "react";
import {
  cancelTransfer,
  listTransfers,
  pauseTransfer,
  resumeTransfer,
  retryTransfer,
  sendTransferNow,
  type Transfer,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { explainError, type PlainError } from "../lib/errorText";
import { pollActivityNow } from "./activity";

export type PendingAction = "cancel" | "retry" | "pause" | "resume" | "send_now";

export interface TransfersState {
  items: Transfer[];
  /** Presses sent and not yet seen in the list. */
  pending: Record<string, PendingAction>;
  /** Per transfer: why a press failed. */
  actionError: Record<string, PlainError>;
  /** Why the last poll failed; null once a poll works again. */
  pollError: PlainError | null;
  loaded: boolean;
}

export const initialTransfers: TransfersState = {
  items: [],
  pending: {},
  actionError: {},
  pollError: null,
  loaded: false,
};

export type TransfersAction =
  | { type: "snapshot"; items: Transfer[] }
  | { type: "poll_failed"; error: PlainError }
  | { type: "action_started"; id: string; action: PendingAction }
  | { type: "action_failed"; id: string; error: PlainError };

const ACTIVE: ReadonlySet<string> = new Set(["queued", "running"]);

export function isActive(t: Transfer): boolean {
  return ACTIVE.has(t.state);
}

/** How long until the list is asked for again: at least every second while something is sent. One
 *  that only waits for its turn changes nothing meanwhile. */
export function transfersPace(items: Transfer[], everyMs: number): number {
  return items.some((t) => t.state === "running") ? Math.min(everyMs, 1000) : everyMs;
}

/** Not over yet: waiting, running or paused. */
export function isUnfinished(t: Transfer): boolean {
  return isActive(t) || t.state === "paused";
}

/** A press is over once the list shows its effect: a cancelled transfer stopped, a retried or
 *  resumed one running again, a paused one paused, one sent now marked so. */
function settled(action: PendingAction, t: Transfer | undefined): boolean {
  if (!t) return true;
  switch (action) {
    case "cancel":
      return !isUnfinished(t);
    case "pause":
      return t.state !== "running" && t.state !== "queued";
    case "send_now":
      return !!t.sendNow || t.state === "running" || !isUnfinished(t);
    case "retry":
    case "resume":
      return isActive(t) || t.state === "done";
  }
}

/** Running, waiting and paused first (in the engine's order), then the finished ones, newest
 *  first. */
export function orderTransfers(items: Transfer[]): Transfer[] {
  const active = items.filter(isUnfinished);
  const finished = items.filter((t) => !isUnfinished(t)).reverse();
  return [...active, ...finished];
}

export function transfersReducer(state: TransfersState, action: TransfersAction): TransfersState {
  switch (action.type) {
    case "snapshot": {
      const byId = new Map(action.items.map((t) => [t.id, t]));
      const pending: Record<string, PendingAction> = {};
      for (const [id, a] of Object.entries(state.pending)) {
        if (!settled(a, byId.get(id))) pending[id] = a;
      }
      const actionError: Record<string, PlainError> = {};
      for (const [id, k] of Object.entries(state.actionError)) {
        if (byId.has(id)) actionError[id] = k;
      }
      return { items: action.items, pending, actionError, pollError: null, loaded: true };
    }
    case "poll_failed":
      return { ...state, pollError: action.error, loaded: true };
    case "action_started": {
      const actionError = { ...state.actionError };
      delete actionError[action.id];
      return { ...state, pending: { ...state.pending, [action.id]: action.action }, actionError };
    }
    case "action_failed": {
      const pending = { ...state.pending };
      delete pending[action.id];
      return { ...state, pending, actionError: { ...state.actionError, [action.id]: action.error } };
    }
  }
}

/** Totals for a summary line. */
export function transfersSummary(items: Transfer[]): {
  active: number;
  failed: number;
  speedBps: number;
  /** The running uploads' ids joined: the speed figures start again when that set changes. */
  runningKey: string;
  /** Bytes sent and to send of the running uploads, for the speed and time left of them all. */
  done: number;
  total: number;
} {
  let active = 0;
  let failed = 0;
  let speedBps = 0;
  let done = 0;
  let total = 0;
  const running: string[] = [];
  for (const t of items) {
    if (isActive(t)) active++;
    if (t.state === "failed") failed++;
    if (t.state === "running") {
      speedBps += t.speedBps;
      running.push(t.id);
      done += t.bytesDone;
      total += t.bytesTotal;
    }
  }
  return { active, failed, speedBps, runningKey: running.sort().join(","), done, total };
}

const PRESS: Record<PendingAction, (id: string) => Promise<void>> = {
  cancel: cancelTransfer,
  retry: retryTransfer,
  pause: pauseTransfer,
  resume: resumeTransfer,
  send_now: sendTransferNow,
};

/** The list, asked again every `everyMs` (faster while something is sent). */
export function useTransfers(everyMs = 2000) {
  const [state, dispatch] = useReducer(transfersReducer, initialTransfers);
  const pace = transfersPace(state.items, everyMs);

  const poll = useCallback(async () => {
    try {
      dispatch({ type: "snapshot", items: await listTransfers() });
    } catch (e) {
      dispatch({ type: "poll_failed", error: explainError(e) });
    }
  }, []);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const loop = async () => {
      await poll();
      if (!stopped) timer = setTimeout(loop, pace);
    };
    void loop();
    return () => {
      stopped = true;
      if (timer) clearTimeout(timer);
    };
  }, [poll, pace]);

  const act = useCallback(
    async (id: string, action: PendingAction): Promise<boolean> => {
      dispatch({ type: "action_started", id, action });
      logAction(`transfer ${action}: ${id}`);
      try {
        await PRESS[action](id);
        // Its entry in Activity looks slowly while it is paused.
        pollActivityNow();
        await poll();
        return true;
      } catch (e) {
        dispatch({ type: "action_failed", id, error: explainError(e) });
        return false;
      }
    },
    [poll],
  );

  return {
    state,
    cancel: (id: string) => act(id, "cancel"),
    retry: (id: string) => act(id, "retry"),
    pause: (id: string) => act(id, "pause"),
    resume: (id: string) => act(id, "resume"),
    sendNow: (id: string) => act(id, "send_now"),
    refresh: poll,
  };
}
