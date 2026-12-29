/**
 * Quick bring-up: a PS4 that just started, made ready in one go: its bring-up playlist, then the
 * helper, then the playlist on connect. By hand on Connection; by itself where Settings › This
 * PS4 says so (lib/bringUp has when). Its status is kept per PS4.
 *
 * And the "playlist on connect" itself, when a helper starts to answer.
 */
import { create } from "zustand";
import { discoverConsoles, EngineError, getConsoleStatus, getEngineVersion, getRunningApp, sendHelper, sendPayloadFile } from "../api/engine";
import { logAction } from "../lib/appLog";
import { autoAction, FRESH, onLight, type Watch } from "../lib/bringUp";
import { errorText, helperSendError } from "../lib/errorText";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { mayAutoSend, stepPort } from "../lib/playlists";
import { stillBusy } from "../lib/restAfterJobs";
import { isTauriEnv } from "../lib/tauriEnv";
import { compareVersions } from "../lib/version";
import { useActivity } from "./activity";
import { consoleSettings } from "./consoleSettings";
import { recheckSoon, useConsoleStatusStore, type ConsoleLight } from "./consoleStatus";
import { useConsolesStore } from "./consoles";
import { sendHelperTo } from "./helperSend";
import { silenceHeld } from "./helperSilence";
import { useInstallQueue } from "./installQueue";
import { tr } from "./lang";
import { startPlaylist, usePayloadPlaylists } from "./payloadPlaylists";
import { pushNotice } from "./toasts";

export type BringUpStatus =
  | { kind: "running"; phase: "playlist" | "helper"; name: string }
  | { kind: "done" }
  | { kind: "failed"; error: string };

export const useBringUp = create<{ byAddr: Record<string, BringUpStatus | undefined> }>(() => ({ byAddr: {} }));

const put = (addr: string, status: BringUpStatus | undefined) =>
  useBringUp.setState((s) => ({ byAddr: { ...s.byAddr, [addr]: status } }));

/** The playlist Quick bring-up sends first to this PS4, if one is chosen and is still there. */
export function bringUpPlaylist(addr: string) {
  const id = consoleSettings(addr).bringUpPlaylist;
  return id ? usePayloadPlaylists.getState().playlists.find((p) => p.id === id) : undefined;
}

/** How long a helper that was just sent has to answer. */
const ANSWER_MS = 45_000;
const LOOK_MS = 3_000;

async function helperAnswers(addr: string): Promise<boolean> {
  for (const until = Date.now() + ANSWER_MS; Date.now() < until; ) {
    const up = await getConsoleStatus(addr, { quiet: true, timeoutMs: 5000 }).then(
      (s) => s.helperUp,
      () => false,
    );
    if (up) return true;
    await new Promise((r) => setTimeout(r, LOOK_MS));
  }
  return false;
}

/** Quick bring-up, pressed. */
export async function bringUp(addr: string, name?: string): Promise<void> {
  if (useBringUp.getState().byAddr[addr]?.kind === "running") return;
  const playlist = bringUpPlaylist(addr);
  try {
    if (playlist && playlist.steps.length > 0) {
      put(addr, { kind: "running", phase: "playlist", name: playlist.name });
      const end = await startPlaylist(addr, playlist.id);
      if (!end || end.outcome === "stopped") {
        put(addr, { kind: "failed", error: tr("bringup_playlist_stopped", { name: playlist.name }) });
        return;
      }
      const bad = end.failures[0];
      if (bad && !playlist.continueOnFailure) {
        put(addr, { kind: "failed", error: tr("playlist_status_failed", { step: bad.step + 1, error: bad.error }) });
        return;
      }
    }
    put(addr, { kind: "running", phase: "helper", name: "" });
    // The same one runs already, or the person said no to what was asked.
    if (!(await sendHelperTo(addr, name, { how: "quick bring-up" }))) {
      const up = useConsoleStatusStore.getState().byAddr[addr]?.light === "up";
      put(addr, up ? { kind: "done" } : undefined);
      return;
    }
    if (!(await helperAnswers(addr))) {
      put(addr, { kind: "failed", error: tr("bringup_no_answer") });
      return;
    }
    recheckSoon(addr);
    put(addr, { kind: "done" });
  } catch (e) {
    put(addr, { kind: "failed", error: helperSendError(tr, e) });
  }
}

// ------------------------------------------------------------------ by itself

/** Not the same moment on each device that has this on: the first one's helper is seen by the
 *  others before they try. */
const LATER_MS = Math.random() * 30_000;

const watches = new Map<string, Watch>();
/** PS4s something is being sent to now. */
const working = new Set<string>();
/** The helper version an automatic update was last tried over, per PS4: once each. */
const updated = new Map<string, string>();

/** The person turned this PS4's helper off: it is not sent by itself until the PS4 was away. */
export function helperStoppedByHand(addr: string): void {
  watches.set(addr, { ...(watches.get(addr) ?? FRESH), heldOff: true });
}

/** A game or app is open there: nothing goes to that PS4 by itself until it is closed. No answer
 *  holds nothing back. Without the helper, the PS4 says it on the network. */
export async function gameOpen(addr: string, helperUp: boolean): Promise<boolean> {
  try {
    if (helperUp) return (await getRunningApp(addr, { quiet: true })).running;
    return (await discoverConsoles({ quiet: true })).some((c) => c.addr === addr && !!c.runningTitle);
  } catch {
    return false;
  }
}

/** One try, with nothing on screen unless something was delivered. */
async function tryNow(addr: string, what: "bring-up" | "helper"): Promise<void> {
  // The PS4 went down after a helper send a moment ago: a person sends the next one.
  if (silenceHeld(addr)) return;
  if (await gameOpen(addr, false)) return;
  const note = (patch: Partial<Watch>) => watches.set(addr, { ...(watches.get(addr) ?? FRESH), ...patch });
  note({ tries: (watches.get(addr)?.tries ?? 0) + 1, lastTry: Date.now() });
  // Asked again just before: another device may have sent it meanwhile.
  const now = await getConsoleStatus(addr, { quiet: true, timeoutMs: 5000 }).catch(() => null);
  if (!now || now.helperUp) return recheckSoon(addr);
  const port = usePayloadsStore.getState().ports[addr] ?? ELF_LOADER_PORT;
  const playlist = what === "bring-up" ? bringUpPlaylist(addr) : undefined;
  for (const s of playlist?.steps.filter((x) => mayAutoSend(x.path, [])) ?? []) {
    try {
      await sendPayloadFile(addr, s.path, stepPort(s, port), { quiet: true });
      note({ delivered: true });
    } catch {
      // The first one refused: no loader yet, nothing was sent. Later ones: as its playlist says.
      if (!watches.get(addr)?.delivered) return;
      if (!playlist?.continueOnFailure) break;
    }
    if (s.sleepMs > 0) await new Promise((r) => setTimeout(r, s.sleepMs));
  }
  try {
    await sendHelper(addr, { quiet: true }, usePayloadsStore.getState().helperPortFor(addr));
  } catch {
    return;
  }
  note({ delivered: true });
  logAction(`${what} by itself`);
  const { start, finish } = useActivity.getState();
  finish(start("helper", useConsolesStore.getState().consoles.find((c) => c.addr === addr)?.name || addr, { addr }), "done");
  pushNotice("success", tr("helper_sent"));
  recheckSoon(addr);
}

/** An older helper, and nothing running here or there: this app's is sent. The engine looks at
 *  the PS4's own work and other devices' too, and refuses when there is any. */
async function updateNow(addr: string, version: string): Promise<void> {
  if (silenceHeld(addr)) return;
  const ours = (await getEngineVersion({ quiet: true }).catch(() => null))?.version;
  if (!ours || (compareVersions(version, ours) ?? 0) >= 0 || updated.get(addr) === `${version}>${ours}`) return;
  if (stillBusy(addr, useActivity.getState().entries, useInstallQueue.getState().queue)) return;
  const status = await getConsoleStatus(addr, { quiet: true, timeoutMs: 5000 }).catch(() => null);
  // One that can't say what it is doing is left alone.
  if (!status?.helperUp || !status.busy?.idle || status.helperVersion !== version) return;
  if (await gameOpen(addr, true)) return;
  updated.set(addr, `${version}>${ours}`);
  try {
    await sendHelper(addr, { quiet: true }, usePayloadsStore.getState().helperPortFor(addr));
    logAction(`helper updated by itself: ${version} -> ${ours}`);
    pushNotice("success", tr("helper_auto_updated", { version: ours }));
    recheckSoon(addr);
  } catch (e) {
    // Something was at work there after all: tried again later. Else once for each version: the
    // Update button says what is wrong.
    if (e instanceof EngineError && e.reason === "console_busy") updated.delete(addr);
  }
}

/** Looks at every PS4 once. */
export function lookAtBringUp(now = Date.now()): void {
  for (const { addr } of useConsolesStore.getState().consoles) {
    if (working.has(addr)) continue;
    const rt = useConsoleStatusStore.getState().byAddr[addr];
    const set = consoleSettings(addr);
    const what = autoAction(watches.get(addr) ?? FRESH, set, now - LATER_MS);
    const old = set.updateHelper && rt?.light === "up" ? rt.status?.helperVersion : undefined;
    const work = what ? tryNow(addr, what) : old ? updateNow(addr, old) : null;
    if (!work) continue;
    working.add(addr);
    void work.catch(() => undefined).finally(() => working.delete(addr));
  }
}

/** "Playlist on connect": a helper that was seen not answering, and now does. */
function onConnect(addr: string): void {
  const { autoLoader } = usePayloadPlaylists.getState();
  if (!autoLoader.enabled || !autoLoader.playlistId) return;
  startPlaylist(addr, autoLoader.playlistId, { auto: true }).catch((e: unknown) => pushNotice("warn", errorText(tr, e)));
}

let started = false;

/** Watches every saved PS4 while the app is open. The app only: a browser page is not what
 *  should send payloads by itself, and several may be open on one engine. */
export function startBringUpWatch(): void {
  if (started || !isTauriEnv()) return;
  started = true;
  const lights = new Map<string, ConsoleLight>();
  useConsoleStatusStore.subscribe((s) => {
    const now = Date.now();
    for (const [addr, rt] of Object.entries(s.byAddr)) {
      const was = lights.get(addr);
      if (was === rt.light) continue;
      lights.set(addr, rt.light);
      watches.set(addr, onLight(watches.get(addr) ?? FRESH, rt.light, now));
      if (rt.light === "up" && (was === "idle" || was === "down")) onConnect(addr);
    }
  });
  setInterval(() => lookAtBringUp(), 15_000);
}
