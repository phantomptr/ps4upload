/**
 * The PS4 stays out of rest mode while the app works with it: one that rested by itself in the
 * middle of a long upload or install ended it. Every two minutes the helper is asked to start the
 * PS4's idle time again (payload/src/power_tick.h), for each PS4 as its Settings say.
 */
import { powerTick } from "../api/engine";
import { keepPs4AwakeTargets } from "../lib/keepPs4Awake";
import { useActivity } from "./activity";
import { consoleSettings } from "./consoleSettings";
import { useConsolesStore } from "./consoles";
import { useConsoleStatusStore } from "./consoleStatus";
import { useInstallQueue } from "./installQueue";

export const TICK_MS = 2 * 60_000;
/** How often it is looked at again with nothing else changing. */
const LOOK_MS = 20_000;

/** When each PS4 was last asked. */
const asked = new Map<string, number>();
/** The helper version of a PS4 that said it cannot: not asked again until another one runs. */
const cannot = new Map<string, string>();

export function lookAtKeepPs4Awake(now = Date.now()): void {
  const byAddr = useConsoleStatusStore.getState().byAddr;
  const targets = keepPs4AwakeTargets(
    (addr) => consoleSettings(addr).keepPs4Awake,
    useConsolesStore.getState().consoles.map((c) => c.addr),
    byAddr,
    useActivity.getState().entries,
    useInstallQueue.getState().queue,
  );
  for (const addr of targets) {
    const version = byAddr[addr]?.status?.helperVersion ?? "";
    if (cannot.get(addr) === version || now - (asked.get(addr) ?? -TICK_MS) < TICK_MS) continue;
    asked.set(addr, now);
    powerTick(addr).then(
      (ok) => {
        if (!ok) cannot.set(addr, version);
      },
      () => {
        // The helper may be between two connections: the next time is soon enough.
      },
    );
  }
}

let started = false;

export function startKeepPs4Awake(): void {
  if (started || typeof window === "undefined") return;
  started = true;
  // A job that starts, or a PS4 that answers, is seen at once.
  useActivity.subscribe(() => lookAtKeepPs4Awake());
  useConsoleStatusStore.subscribe(() => lookAtKeepPs4Awake());
  setInterval(() => lookAtKeepPs4Awake(), LOOK_MS);
}
