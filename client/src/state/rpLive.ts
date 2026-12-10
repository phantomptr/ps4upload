/**
 * The Remote Play stream the app shows, kept outside the Play screen: leaving Play keeps the
 * picture going in a small window over the other screens (layout/RemotePlayMini.tsx), and coming
 * back takes it up where it was. One stream at a time, with one canvas that moves to whichever
 * place shows it. A controller and keys reach the PS4 only while Play has it.
 */
import { create } from "zustand";
import { nextKeyboard, type RpKeyboardState } from "../lib/rpKeyboard";
import type { RpStage } from "../lib/rpFrames";
import { IDLE_PAD } from "../lib/rpPad";
import { canDecodeVideo, RpStream, type RpStreamEvents } from "../lib/rpStream";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { tvModeOnNow } from "./tvMode";

const MINI_KEY = "ps4upload.rp.mini.v1";
/** Play's sound level, 0 to 1, kept between sessions. */
export const RP_VOLUME_KEY = "ps4upload.rp.volume.v1";

export function loadVolume(): number {
  const raw = safeGetItem(RP_VOLUME_KEY);
  const v = Number(raw);
  return raw !== null && Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 1;
}

/** What a place that takes the stream over has to know of it. */
export interface RpSeen {
  stage: RpStage;
  picture: boolean;
  noSound: boolean;
  noVideo: boolean;
  passcode: { retry: boolean; seq: number } | null;
  keyboard: RpKeyboardState | null;
}

export interface LiveStream {
  addr: string;
  stream: RpStream;
  canvas: HTMLCanvasElement;
  seen: RpSeen;
  /** Play has it: what it is told as it happens. Null: no screen has it. */
  view: RpStreamEvents | null;
}

interface State {
  live: LiveStream | null;
  /** Play has the stream now. */
  held: boolean;
  /** The stream's stage, for the small window. */
  stage: RpStage;
  /** Settings › Picture: the small window on other screens. */
  mini: boolean;
  setMini: (on: boolean) => void;
}

export const useRpLive = create<State>((set) => ({
  live: null,
  held: false,
  stage: "idle",
  mini: safeGetItem(MINI_KEY) !== "0",
  setMini: (on) => {
    safeSetItem(MINI_KEY, on ? "1" : "0");
    set({ mini: on });
  },
}));

/** Opens streams (a test brings its own). */
export type OpenStream = (addr: string, canvas: HTMLCanvasElement, events: RpStreamEvents) => RpStream;
const realStream: OpenStream = (addr, canvas, events) => {
  const s = new RpStream(addr, canvas, events);
  s.open();
  return s;
};

/** How the stream's canvas is drawn where it is now. */
export function showLiveAs(live: LiveStream, className: string, fit: string, filter = ""): void {
  live.canvas.className = className;
  live.canvas.style.objectFit = fit;
  live.canvas.style.filter = filter;
}

/** The box over the picture was answered: it is not asked again on coming back. */
export function liveAnswered(what: "passcode" | "keyboard"): void {
  const live = useRpLive.getState().live;
  if (live) live.seen[what] = null;
}

/** Ends the app's side of the stream; the session with the PS4 runs on until it is stopped. */
export function closeLive(which: LiveStream | null = useRpLive.getState().live): void {
  if (!which) return;
  if (useRpLive.getState().live === which) useRpLive.setState({ live: null, held: false, stage: "idle" });
  which.canvas.remove();
  which.stream.close();
}

/** Play takes the stream with the PS4 at `addr`: the one that runs, or a new one. Null where a
 *  stream can't be shown at all. */
export function takeLive(addr: string, view: RpStreamEvents, open: OpenStream = realStream): LiveStream | null {
  const now = useRpLive.getState().live;
  if (now && now.addr === addr) {
    now.view = view;
    now.stream.pauseInput("away", false);
    useRpLive.setState({ held: true });
    return now;
  }
  closeLive(now);
  if (!canDecodeVideo() && open === realStream) return null;
  const canvas = document.createElement("canvas");
  canvas.dataset.testid = "rp-canvas";
  const seen: RpSeen = { stage: "starting", picture: false, noSound: false, noVideo: false, passcode: null, keyboard: null };
  let passcodes = 0;
  const live: LiveStream = { addr, canvas, seen, view, stream: undefined as unknown as RpStream };
  const mine = () => useRpLive.getState().live === live;
  live.stream = open(addr, canvas, {
    stage: (st, error) => {
      seen.stage = st;
      if (st !== "passcode") seen.passcode = null;
      if (st === "idle") seen.keyboard = null;
      if (mine()) useRpLive.setState({ stage: st });
      live.view?.stage(st, error);
      if (st === "idle") closeLive(live);
    },
    passcode: (retry, waitS) => {
      seen.passcode = { retry, seq: ++passcodes };
      live.view?.passcode?.(retry, waitS);
    },
    keyboard: (m) => {
      seen.keyboard = nextKeyboard(seen.keyboard, m);
      live.view?.keyboard?.(m);
    },
    picture: (w, h) => {
      seen.picture = true;
      live.view?.picture?.(w, h);
    },
    noSound: () => {
      seen.noSound = true;
      live.view?.noSound?.();
    },
    noVideo: (why) => {
      seen.noVideo = true;
      live.view?.noVideo?.(why);
    },
  });
  useRpLive.setState({ live, held: true, stage: "starting" });
  return live;
}

/** Play lets the stream go (another screen is on show): on in the small window, or closed when
 *  that is off, in TV mode, or with no picture to show. */
export function leaveLive(live: LiveStream): void {
  live.view = null;
  if (useRpLive.getState().live !== live) return;
  const s = live.stream;
  // Nothing held stays held, the microphone goes off, and a controller moves the app's focus,
  // not the game.
  s.pauseInput("away", true);
  s.setKeyboard(false);
  s.setPs(false);
  s.setTouch(null, false);
  s.setScreenPad(IDLE_PAD);
  void s.setMic(false);
  if (document.pointerLockElement === live.canvas) void Promise.resolve(document.exitPointerLock?.()).catch(() => undefined);
  if (!useRpLive.getState().mini || live.seen.noVideo || tvModeOnNow()) closeLive(live);
  else useRpLive.setState({ held: false });
}
