// "The PS4 stopped answering right after the helper was sent".
//
// The engine watches the status checks after every helper send, and when the PS4 stops
// answering at all within about a minute and a half it records it (engine helper_silence.rs)
// and holds unattended sends to that PS4 for 30 minutes or until a person sends one that goes
// through. This reads that record for the saved PS4s (an engine-local read: the PS4 is not
// asked), tells the person once (a bell entry and a toast), and feeds the Connection screen's
// notice.

import { useEffect } from "react";
import { create } from "zustand";

import { useConsolesStore } from "./consoles";
import { getEngineUrl } from "./engine";
import { tr } from "./lang";
import { log } from "./logs";
import { pushNotification } from "./notifications";
import { pushNotice } from "./toasts";

/** The engine's record (GET /api/ps4/helper-silence). */
export interface HelperSilence {
  at_unix_ms: number;
  helper_from: string | null;
  sent_by: string;
  seconds_after_send: number;
}

export interface SilenceView {
  silence: HelperSilence;
  /** Something on the PS4 answered since. */
  answeredSince: boolean;
  /** Unattended helper sends to this PS4 are held. */
  held: boolean;
}

export interface HelperSilenceState {
  /** By PS4 address. */
  byAddr: Record<string, SilenceView>;
  /** Notices the person closed, by address: the record's time. */
  dismissed: Record<string, number>;
}

export const useHelperSilenceStore = create<HelperSilenceState>(() => ({ byAddr: {}, dismissed: {} }));

/** Reads the engine's answer; null for nothing to say (or an engine from before the route). */
export function readSilence(json: unknown): SilenceView | null {
  if (!json || typeof json !== "object") return null;
  const o = json as Record<string, unknown>;
  const s = o.silence;
  if (!s || typeof s !== "object") return null;
  const r = s as Record<string, unknown>;
  if (typeof r.at_unix_ms !== "number") return null;
  return {
    silence: {
      at_unix_ms: r.at_unix_ms,
      helper_from: typeof r.helper_from === "string" && r.helper_from ? r.helper_from : null,
      sent_by: typeof r.sent_by === "string" && r.sent_by ? r.sent_by : "by_hand",
      seconds_after_send: typeof r.seconds_after_send === "number" ? r.seconds_after_send : 0,
    },
    answeredSince: o.answered_since === true,
    held: o.held === true,
  };
}

/** Whether this app must not send the helper to `addr` by itself now. */
export function silenceHeld(addr: string): boolean {
  return useHelperSilenceStore.getState().byAddr[addr]?.held === true;
}

/** The Connection screen's notice for `addr`, or null. */
export function silenceNoticeFor(s: HelperSilenceState, addr: string): SilenceView | null {
  const v = s.byAddr[addr];
  if (!v || v.answeredSince) return null;
  if (s.dismissed[addr] === v.silence.at_unix_ms) return null;
  return v;
}

export function dismissSilenceNotice(addr: string): void {
  const v = useHelperSilenceStore.getState().byAddr[addr];
  if (!v) return;
  useHelperSilenceStore.setState((s) => ({ dismissed: { ...s.dismissed, [addr]: v.silence.at_unix_ms } }));
}

/** Records already told about (by address: the record's time). */
const told = new Map<string, number>();

/** Takes one PS4's answer: stores it, and tells the person about a new record once. */
export function applySilence(addr: string, view: SilenceView | null): void {
  const cur = useHelperSilenceStore.getState().byAddr[addr] ?? null;
  if (view === null) {
    if (!cur) return;
    useHelperSilenceStore.setState((s) => {
      const byAddr = { ...s.byAddr };
      delete byAddr[addr];
      return { byAddr };
    });
    return;
  }
  if (
    !cur ||
    cur.silence.at_unix_ms !== view.silence.at_unix_ms ||
    cur.answeredSince !== view.answeredSince ||
    cur.held !== view.held
  ) {
    useHelperSilenceStore.setState((s) => ({ byAddr: { ...s.byAddr, [addr]: view } }));
  }
  if (told.get(addr) === view.silence.at_unix_ms || view.answeredSince) return;
  told.set(addr, view.silence.at_unix_ms);
  pushNotification("warning", { titleKey: "helper_silence_title", bodyKey: "helper_silence_body", link: "/connection" });
  pushNotice("warn", `${tr("helper_silence_title")}. ${tr("helper_silence_body")}`);
  log.warn(
    "payload",
    `${addr} stopped answering ${view.silence.seconds_after_send}s after a helper send (old helper ${view.silence.helper_from ?? "?"}); the helper is not sent by itself there for now`,
  );
}

/** How often each saved PS4's record is read (engine-local, cheap). */
export const SILENCE_POLL_MS = 10_000;

async function fetchSilence(addr: string): Promise<SilenceView | null | undefined> {
  try {
    const r = await fetch(`${getEngineUrl()}/api/ps4/helper-silence?addr=${encodeURIComponent(addr)}`, {
      signal: AbortSignal.timeout(5_000),
    });
    if (!r.ok) return undefined; // an engine without the route: nothing known
    return readSilence(await r.json());
  } catch {
    return undefined;
  }
}

/** Reads every PS4 in `addrs`, once. */
export async function pollSilences(addrs: readonly string[], fetcher = fetchSilence): Promise<void> {
  await Promise.all(
    addrs.map(async (a) => {
      const v = await fetcher(a);
      if (v !== undefined) applySilence(a, v);
    }),
  );
}

/** AppShell: the saved PS4s' records, read every few seconds while the window shows. */
export function useHelperSilenceWatch(): void {
  const addrs = useConsolesStore((s) => s.consoles.map((c) => c.addr).join("\n"));
  useEffect(() => {
    const list = addrs ? addrs.split("\n") : [];
    if (list.length === 0) return;
    const read = () => {
      if (typeof document === "undefined" || document.visibilityState !== "hidden") void pollSilences(list);
    };
    read();
    const id = window.setInterval(read, SILENCE_POLL_MS);
    return () => window.clearInterval(id);
  }, [addrs]);
}

/** Test seam. */
export function resetHelperSilence(): void {
  told.clear();
  useHelperSilenceStore.setState({ byAddr: {}, dismissed: {} });
}
