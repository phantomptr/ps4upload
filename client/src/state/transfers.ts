/**
 * The transfer list: the engine's `GET /api/transfers` polled while a screen shows it, plus the
 * cancel/retry presses in flight. `transfersReducer` is pure (state/transfers.test.ts).
 */
import { useEffect, useReducer, useCallback } from "react";
import {
  cancelTransfer,
  listTransfers,
  retryTransfer,
  type Transfer,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { explainError, type PlainError } from "../lib/errorText";

export type PendingAction = "cancel" | "retry";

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

/** A press is over once the list shows its effect: a cancelled transfer stopped, a retried one
 *  running again. */
function settled(action: PendingAction, t: Transfer | undefined): boolean {
  if (!t) return true;
  return action === "cancel" ? !isActive(t) : isActive(t) || t.state === "done";
}

/** Running and queued first (in the engine's order), then the finished ones, newest first. */
export function orderTransfers(items: Transfer[]): Transfer[] {
  const active = items.filter(isActive);
  const finished = items.filter((t) => !isActive(t)).reverse();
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
} {
  let active = 0;
  let failed = 0;
  let speedBps = 0;
  for (const t of items) {
    if (isActive(t)) active++;
    if (t.state === "failed") failed++;
    if (t.state === "running") speedBps += t.speedBps;
  }
  return { active, failed, speedBps };
}

/** The list, asked again every `everyMs` (faster while something runs). */
export function useTransfers(everyMs = 2000) {
  const [state, dispatch] = useReducer(transfersReducer, initialTransfers);
  const anyActive = state.items.some(isActive);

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
      if (!stopped) timer = setTimeout(loop, anyActive ? Math.min(everyMs, 1000) : everyMs);
    };
    void loop();
    return () => {
      stopped = true;
      if (timer) clearTimeout(timer);
    };
  }, [poll, everyMs, anyActive]);

  const act = useCallback(
    async (id: string, action: PendingAction): Promise<boolean> => {
      dispatch({ type: "action_started", id, action });
      logAction(`transfer ${action}: ${id}`);
      try {
        await (action === "cancel" ? cancelTransfer(id) : retryTransfer(id));
        await poll();
        return true;
      } catch (e) {
        dispatch({ type: "action_failed", id, error: explainError(e) });
        return false;
      }
    },
    [poll],
  );

  return { state, cancel: (id: string) => act(id, "cancel"), retry: (id: string) => act(id, "retry"), refresh: poll };
}
