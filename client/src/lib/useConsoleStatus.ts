import { useCallback, useEffect, useRef, useState } from "react";
import {
  EngineError,
  getConsoleStatus,
  getVolumes,
  type ConsoleStatus,
  type Volume,
} from "../api/engine";
import { explainError, type PlainError } from "./errorText";
import { isBlind, useConsoleRuntime } from "../state/consoleStatus";
import { UP_MISS_DELAYS_MS, UP_MISS_THRESHOLD } from "./statusSchedule";
import { compareVersions } from "./version";

export type StatusState =
  | { state: "checking" }
  | { state: "done"; status: ConsoleStatus }
  | { state: "error"; error: PlainError };

/** Why the status call failed: the engine answered but the PS4 did not is "no answer from this
 *  PS4", unless the engine said something more precise (not paired, another console...). */
export function statusError(e: unknown): PlainError {
  const p = explainError(e);
  if (
    e instanceof EngineError &&
    e.kind === "http" &&
    (p.key === "err_console_unreachable" || p.key === "err_request_failed")
  ) {
    return { ...p, key: "console_no_answer" };
  }
  return p;
}

/** What a status says about the helper, against the engine's version (they ship together). */
export function helperState(
  s: StatusState,
  engineVersion: string | undefined,
): { up: boolean; needsPairing: boolean; old: boolean; version?: string } {
  const up = s.state === "done" && s.status.helperUp;
  const version = s.state === "done" ? s.status.helperVersion : undefined;
  const needsPairing = up && s.state === "done" && s.status.paired === false;
  // One that has not let this device in is never offered a send: pairing comes first.
  const old =
    up && !needsPairing && !!version && !!engineVersion && (compareVersions(version, engineVersion) ?? 0) < 0;
  return { up, needsPairing, old, version };
}

/** Hands out one ticket per request; only the newest one still counts. A reply for a console
 *  that is no longer selected, or slower than a newer request, is dropped by its ticket. */
export function latestOnly(): { begin: () => () => boolean; drop: () => void } {
  let seq = 0;
  return {
    begin: () => {
      const mine = ++seq;
      return () => mine === seq;
    },
    /** Makes every ticket handed out so far stale (the console changed). */
    drop: () => {
      seq++;
    },
  };
}

/** The PS4's helper state and drives, asked again every `everyMs` while the page is visible.
 *  `volumes` is null until a running helper answers (and for one without the call). */
export function useConsoleStatus(
  addr: string | undefined,
  everyMs = 15000,
): { status: StatusState; volumes: Volume[] | null; refresh: () => Promise<void> } {
  const [status, setStatus] = useState<StatusState>({ state: "checking" });
  const [volumes, setVolumes] = useState<Volume[] | null>(null);
  // A slow reply for the previous console (or an older request) must not land on this one.
  const [latest] = useState(latestOnly);
  // Failed checks in a row since the helper last answered: one miss is not "down".
  const miss = useRef<{ n: number; up: boolean; timer?: ReturnType<typeof setTimeout> }>({ n: 0, up: false });
  const readRef = useRef<(quiet: boolean) => Promise<void>>(async () => {});

  const read = useCallback(
    async (quiet: boolean) => {
      if (!addr) return;
      const current = latest.begin();
      /** Counts a miss; true while it is not believed yet (it is checked again in seconds). */
      const missed = (): boolean => {
        const m = miss.current;
        m.n += 1;
        if (!m.up || m.n >= UP_MISS_THRESHOLD) return false;
        clearTimeout(m.timer);
        m.timer = setTimeout(() => void readRef.current(true), UP_MISS_DELAYS_MS[m.n - 1]);
        return true;
      };
      if (!quiet) setStatus({ state: "checking" });
      try {
        const s = await getConsoleStatus(addr, { quiet });
        if (!current()) return;
        if (!s.helperUp && quiet && missed()) return;
        if (s.helperUp) miss.current = { n: 0, up: true };
        else miss.current.up = false;
        setStatus({ state: "done", status: s });
        if (s.helperUp && s.paired !== false) {
          getVolumes(addr, { quiet }).then(
            (v) => {
              if (current()) setVolumes(v);
            },
            () => {
              if (current()) setVolumes(null);
            },
          );
        } else {
          setVolumes(null);
        }
      } catch (e) {
        if (!current()) return;
        // The engine itself did not answer: that says nothing about the PS4 (and the shell
        // says the engine is down).
        if (quiet && ((isBlind(e) && miss.current.up) || missed())) return;
        miss.current.up = false;
        setVolumes(null);
        setStatus({ state: "error", error: statusError(e) });
      }
    },
    [addr, latest],
  );
  useEffect(() => {
    readRef.current = read;
  }, [read]);

  useEffect(() => {
    latest.drop();
    miss.current = { n: 0, up: false };
    setStatus({ state: "checking" });
    setVolumes(null);
    if (!addr) return;
    let stopped = false;
    void read(false);
    const timer = setInterval(() => {
      if (!stopped && document.visibilityState !== "hidden") void read(true);
    }, everyMs);
    return () => {
      stopped = true;
      clearInterval(timer);
      clearTimeout(miss.current.timer);
      latest.drop();
    };
  }, [addr, everyMs, read, latest]);

  // The shell saw the helper come, go, or let this device in: show it here too, now.
  const { light } = useConsoleRuntime(addr);
  const lastLight = useRef(light);
  useEffect(() => {
    const before = lastLight.current;
    lastLight.current = light;
    if (before !== light && before !== "unknown") void read(true);
  }, [light, read]);

  const refresh = useCallback(() => read(false), [read]);
  return { status, volumes, refresh };
}
