import { create } from "zustand";

import { rpStatus } from "../api/remotePlay";
import { useConsolesStore } from "./consoles";
import {
  DEFAULT_KEYMAP,
  FIT_ORDER,
  IDLE_PAD,
  PadButton,
  RemotePlayStream,
  loadKeymap,
  mergePads,
  padFromGamepads,
  padFromKeys,
  swipesFromKeys,
  saveKeymap,
  type KeyAction,
  type PadState,
  type PictureFit,
  type StreamError,
  type StreamPhase,
  type StreamStats,
  type PasscodeAsk,
  type StickDeadzones,
} from "../lib/remotePlayStream";
import { hostRoom } from "../lib/room/hostRoom";
import { chordKey } from "../lib/room/padChords";
import { backgroundPadsAvailable, dedupeAppPads, gamepadsOf, padsLive } from "../lib/nativePad";
import { deadzonesFor, profileFor } from "../lib/padProfiles";
import { isMobile } from "../lib/platform";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { holdAwake } from "../lib/holdAwake";
import { setGameMode } from "../lib/gameMode";
import { setPadForwardReason } from "../lib/androidPadBridge";
import "../lib/padTouchpadNative";
import { padMotion, padPsHeld, padTouchState, setPadTouchpad } from "../lib/padTouchpad";
import { nativePadStats, padOutputCapable, PadLight, PadRumble } from "../lib/padOutput";
import { currentMotion } from "../lib/rpMotion";
import { applyControls } from "../lib/gameControls";
import { DEFAULT_PICTURE, firstPicture, readPicture, type PictureTools } from "../lib/rpPicture";
import { SwipePlayer } from "../lib/padSwipe";
import { DEFAULT_BUTTON_MAP, readButtonMap, remapPad, swipesHeld, type ButtonMap } from "../lib/rpButtonMap";
import { comboToPs } from "../lib/psButton";
import { nextKeyboard, type RpKeyboardState } from "../lib/rpKeyboard";
import { pushNotice } from "./toasts";
import { log } from "./logs";
import { trStatic } from "../lib/trStatic";
import { currentControls, rpControls } from "./gameControls";
import { CAPTURE_LIGHT, captureWanted } from "../lib/capturePicture";
import { readOldRpPrefs } from "./rpOldPrefs";
import { isPlayStationPortal } from "../lib/platform";

/** How Remote Play looks and behaves on this device. */
export interface RpPrefs {
  res: "1920x1080" | "1280x720";
  fps: 60 | 30;
  /** How the picture fills its place: whole with black bars, cropped, or stretched. */
  fit: PictureFit;
  /** fps, bitrate and delay over the picture. */
  showStats: boolean;
  volume: number;
  muted: boolean;
  /** Sound kept ready, ms: lower is less delay, higher rides out a busy network. */
  audioBufferMs: number;
  /** How long a session waits for the app to come back after it left, s. */
  keepAliveS: number;
  /** Clicking the picture takes the keyboard and hides the pointer. */
  capturePointer: boolean;
  /** While the stream has the keyboard and mouse, a faint "⌃ ⌥ to release" shows over the
   *  picture (Settings › Controls › Shortcuts). */
  kbmChip: boolean;
  /** Esc held (in a window) gives the keyboard and mouse back too, besides the release key. */
  escHoldRelease: boolean;
  rumble: boolean;
  /** The controller drawn over the picture: on touch screens (auto), always, or never. */
  touchControls: "auto" | "on" | "off";
  /** How solid the on-screen controller is drawn, 0.25 (faint) to 1. */
  touchOpacity: number;
  /** The on-screen controller's size. */
  touchSize: "s" | "m" | "l";
  /** A phone's motion sensors as the controller's (gyro aiming, tilt). */
  motion: boolean;
  /** Least delay: the smallest sound buffer and short picture queues (more dropped frames on a
   *  busy network). */
  lowLatency: boolean;
  /** Offer 720p when a 1080p stream keeps losing frames. */
  autoQuality: boolean;
  /** Microphone for voice chat (experimental): sessions are set up for it and the mic button
   *  shows. Off, a session starts exactly as it did before the mic existed. */
  mic: boolean;
  /** Instant replay: the engine keeps the last this-many seconds (15, 30 or 60) to save with
   *  Save replay; 0 = off. */
  replayS: number;
  /** Picture tools: sharpen, colour, 21:9 crop, sharp pixels (lib/rpPicture.ts). */
  picture: PictureTools;
  /** On a phone, screenshots and clips go to the photo library (lib/rpCapture.ts saveCapture). */
  toPhotos: boolean;
  /** Decode on the graphics card when there is one (auto), or always in software: a way out
   *  of a graphics driver's decoder bug (Windows' hardware HEVC, #538/#575), or the system's
   *  media player (MSE) with WebCodecs never tried ("mse": an older Mac whose WebCodecs says yes
   *  and decodes nothing, #720). */
  decoding: "auto" | "software" | "mse";
  /** The video bitrate asked of the console, kbit/s; 0 = Auto (15 Mbps at 1080p, 10 at 720p).
   *  Go live sends the console's video on as it is, so this is what a streaming site gets. */
  bitrateKbps: number;
  /** What each controller button sends (lib/rpButtonMap.ts); empty = each sends itself. */
  buttonMap: ButtonMap;
  /** Create + Options held together send PS (for a controller whose own home button the system
   *  takes). Off: games may use the two together. */
  psCombo: boolean;
  /** The controller keeps driving the console while another app is in front (#1078), in the
   *  desktop apps that read controllers themselves (lib/nativePad.ts backgroundPadsAvailable).
   *  The keyboard and mouse still need the app in front. */
  padInBackground: boolean;
  /** The mouse on the picture works the PS4's touch pad (a drag; the right button presses it). */
  mouseTouchpad: boolean;
  /** The dead zone for a controller with none of its own (Settings › Controls), 0 to 0.95. */
  deadzone: number | null;
  /** On other screens of the app, the picture in a small floating window (layout/RemotePlayMini). */
  miniPlayer: boolean;
  /** Android app: leaving the app while playing keeps the picture floating over other apps
   *  (Android's picture in picture, lib/androidPip.ts). */
  systemPip: boolean;
  /** Desktop app: the picture-in-picture window stays on top of other windows (lib/pipOnTop.ts). */
  pipOnTop: boolean;
  /** Desktop app: resizing the picture-in-picture window keeps the picture's shape, no black
   *  bars (lib/pipShape.ts). */
  pipKeepShape: boolean;
  /** What a new session starts with: the picture, sound and controller on this device, or none
   *  of them (Go live and Play Together keep getting the stream; #670, #649). */
  pictureHere: boolean;
}

export const DEFAULT_RP_PREFS: RpPrefs = {
  // 1080p is for a PS4 Pro: any other PS4 sends 720p.
  res: "1280x720",
  fps: 60,
  fit: "fit",
  showStats: false,
  volume: 1,
  muted: false,
  audioBufferMs: 60,
  keepAliveS: 60,
  capturePointer: true,
  kbmChip: true,
  escHoldRelease: true,
  rumble: true,
  touchControls: "auto",
  touchOpacity: 1,
  touchSize: "m",
  motion: false,
  lowLatency: false,
  autoQuality: true,
  mic: false,
  replayS: 0,
  picture: firstPicture(isMobile()),
  toPhotos: true,
  decoding: "auto",
  bitrateKbps: 0,
  buttonMap: DEFAULT_BUTTON_MAP,
  psCombo: false,
  padInBackground: false,
  mouseTouchpad: false,
  deadzone: null,
  miniPlayer: true,
  systemPip: true,
  pipOnTop: true,
  pipKeepShape: true,
  pictureHere: true,
};

/** The smallest sound buffer the Sound buffer setting offers. */
export const LOWEST_AUDIO_BUFFER_MS = 40;

/** The sound buffer in use: the smallest one in low-latency mode, else the one chosen. */
export function audioBufferFor(p: Pick<RpPrefs, "lowLatency" | "audioBufferMs">): number {
  return p.lowLatency ? Math.min(LOWEST_AUDIO_BUFFER_MS, p.audioBufferMs) : p.audioBufferMs;
}

/** What the Mute / Sound on button changes. It reads muted the way the button shows it (muted, or
 *  the volume at 0): at volume 0 one press is Sound on, not a "mute" that leaves it silent. */
export function soundToggle(p: Pick<RpPrefs, "muted" | "volume">): Partial<RpPrefs> {
  return p.muted || p.volume === 0 ? { muted: false, volume: p.volume || 1 } : { muted: true };
}

const PREFS_KEY = "ps4upload.rp_prefs.v1";

/** The bitrates Settings › Picture offers (kbit/s; 0 = Auto), highest first. The engine takes
 *  2000..=50000 (rp_ws.rs). */
export const RP_BITRATES: readonly number[] = [0, 50000, 40000, 30000, 20000, 15000, 12000, 10000, 8000, 6000, 4500, 3000];

/** The most Auto asks for (1080p); above it a session is one the PS4 may never have been asked
 *  for by its own app. */
export const AUTO_MAX_KBPS = 15000;

/** A session asked above Auto ended before its first picture with an error that can be the PS4
 *  not taking that bitrate (the video side would not start, or the console just ended it): worth
 *  one more try at Auto. Errors that say what else went wrong (busy, asleep, keys, …) are not. */
export function refusedAtBitrate(code: string, askedKbps: number, played: boolean): boolean {
  return (
    !played &&
    askedKbps > AUTO_MAX_KBPS &&
    ["video_refused", "console_ended", "lost", "other"].includes(code)
  );
}

/** Set once a PlayStation Portal's old "on" was looked at ([dropOldPortalPad]). */
const PORTAL_PAD_KEY = "ps4upload.rp_portal_pad.v1";

/** Before 14.0.16 the on-screen controller could be saved as on, on a PlayStation Portal too, and that
 *  came before its default (off) after an update. Such an "on" is dropped once; one chosen after
 *  that stays. Seen on a real Portal with PS5Upload. */
function dropOldPortalPad(): void {
  if (!isPlayStationPortal() || safeGetItem(PORTAL_PAD_KEY)) return;
  safeSetItem(PORTAL_PAD_KEY, "1");
  const raw = safeGetItem(PREFS_KEY);
  const saved = raw ? (JSON.parse(raw) as Partial<RpPrefs>) : readOldRpPrefs();
  if (saved.touchControls === "on") safeSetItem(PREFS_KEY, JSON.stringify({ ...saved, touchControls: "auto" }));
}

export function loadRpPrefs(): RpPrefs {
  try {
    dropOldPortalPad();
    const raw = safeGetItem(PREFS_KEY);
    const saved = raw ? (JSON.parse(raw) as Partial<RpPrefs>) : readOldRpPrefs();
    const p = { ...DEFAULT_RP_PREFS, ...saved };
    const bitrateKbps = RP_BITRATES.includes(p.bitrateKbps) ? p.bitrateKbps : 0;
    // A value this version has no use for (hand-edited, a restored backup) falls back: `res` is
    // split into numbers for the session, so a bad one would fail every stream.
    const one = <T,>(v: T, allowed: readonly T[], fallback: T): T => (allowed.includes(v) ? v : fallback);
    return {
      ...p,
      res: one(p.res, ["1920x1080", "1280x720"], DEFAULT_RP_PREFS.res),
      fps: one(p.fps, [60, 30], DEFAULT_RP_PREFS.fps),
      fit: one(p.fit, FIT_ORDER, DEFAULT_RP_PREFS.fit),
      touchSize: one(p.touchSize, ["s", "m", "l"], DEFAULT_RP_PREFS.touchSize),
      decoding: one(p.decoding, ["auto", "software", "mse"], DEFAULT_RP_PREFS.decoding),
      bitrateKbps,
      // Saved before there were picture tools: as the PS4 sends it, as then.
      picture: !saved.picture && (raw || Object.keys(saved).length > 0) ? DEFAULT_PICTURE : readPicture(p.picture),
      buttonMap: readButtonMap(p.buttonMap),
      psCombo: p.psCombo === true,
      padInBackground: p.padInBackground === true,
      pipOnTop: p.pipOnTop !== false,
      pipKeepShape: p.pipKeepShape !== false,
      mouseTouchpad: p.mouseTouchpad === true,
      deadzone: typeof p.deadzone === "number" && p.deadzone >= 0 && p.deadzone <= 0.95 ? p.deadzone : null,
    };
  } catch {
    return DEFAULT_RP_PREFS;
  }
}

/** The console a stream plays. */
export interface RpTarget {
  host: string;
  name: string;
  /** Which paired PS4 user it plays as (the engine's id for the pairing), where there are several. */
  user?: string;
  /** That user's name, when known: the end message names it. */
  userName?: string;
}

/** The capture device's sound plays in place of Remote Play's (state/capturePicture.ts). */
let captureSound = false;

/** Remote Play's volume: none while muted or while a capture device's sound plays instead. */
function rpVolume(p: Pick<RpPrefs, "muted" | "volume">): number {
  return p.muted || captureSound ? 0 : p.volume;
}

/** The capture device's sound took over from Remote Play's (on) or gave it back (off). */
export function setCaptureSound(on: boolean): void {
  captureSound = on;
  const s = useRemotePlayStore.getState();
  s.stream?.setVolume(rpVolume(s.prefs));
}

/** The fixed-for-a-session settings a restart may change for that session alone. */
export type SessionQuality = Partial<Pick<RpPrefs, "res" | "bitrateKbps" | "pictureHere">>;

interface RpState {
  stream: RemotePlayStream | null;
  target: RpTarget | null;
  phase: StreamPhase | null;
  error: StreamError | null;
  stats: StreamStats | null;
  light: [number, number, number] | null;
  /** The console's on-screen keyboard is open (lib/rpKeyboard.ts); the stream shows a text box. */
  keyboard: RpKeyboardState | null;
  /** The text box is closed here (done or cancelled) before the console says so. */
  closeKeyboard: () => void;
  /** Counts the stops the engine held back because friends are playing: each is asked about. */
  stopAsk: number;
  /** The console waits for the user's sign-in passcode (`seq` changes with each ask). Only
   *  whether it asks lives here: the digits are sent straight on and never kept. */
  passcode: (PasscodeAsk & { seq: number }) | null;
  answerPasscode: (digits: string) => void;
  cancelPasscode: () => void;
  prefs: RpPrefs;
  keymap: Record<string, KeyAction>;
  /** The Remote Play screen is on show: only then do controllers drive the console. */
  onScreen: boolean;
  /** The picture is in picture in picture, and how: a window of its own (desktop app popup or
   *  the browser's Document Picture-in-Picture), or the browser's video picture in picture. */
  pip: PipKind | null;
  /** The picture-in-picture window, when the picture is in one (not for "video"). */
  pipWindow: Window | null;
  /** What this session runs at instead of the saved prefs ("Switch to 720p", Go live's restart).
   *  Ends with the session: the saved settings are what the next one starts with. */
  sessionQuality: SessionQuality | null;
  /** What the last start asked for (kept after it ends): "Restart with the same settings". */
  lastQuality: SessionQuality | null;
  /** Compare (Settings › Picture tools): left of this part of the picture (0-1) it shows as the PS4
   *  sent it. Null: not comparing. Never saved, and over with the session. */
  compare: number | null;
  setCompare: (at: number | null) => void;
  /** This session's picture on this device: off, nothing is decoded or played here. */
  pictureHere: boolean;
  /** Turn it off or back on for this session (Settings keep what the next one starts with). */
  setPictureHere: (on: boolean) => void;
  start: (t: RpTarget, opts?: { attach?: boolean; quality?: SessionQuality | null }) => Promise<void>;
  stop: () => void;
  /** Stop to start again at once (Play Together stays open). */
  stopForRestart: () => void;
  setPrefs: (p: Partial<RpPrefs>) => void;
  setKeymap: (k: Record<string, KeyAction> | null) => void;
  setOnScreen: (v: boolean) => void;
  setPip: (kind: PipKind | null, win?: Window | null) => void;
}

/** popup: the desktop app's always-on-top window; document: the browser's Document
 *  Picture-in-Picture; video: the browser's video picture in picture (picture only). */
export type PipKind = "popup" | "document" | "video";

// rpInput and pauseRpInput live in ./rpInput (kept small: the friend's and the phone's pages
// read rpInput, and importing this store would carry all of Remote Play into them).
export { pauseRpInput, rpInput } from "./rpInput";
import { rpInput } from "./rpInput";

/** Controllers as every window showing the stream sees them. A hidden page's list can be a
 *  stale snapshot (buttons stuck down), so only visible ones count. Read once each: the same
 *  pad seen by two windows counts once (padFromGamepads takes the strongest). */
export function rpGamepads(): Array<Gamepad | null> {
  const out: Array<Gamepad | null> = [];
  const pip = useRemotePlayStore.getState().pipWindow;
  const opts = { background: padsInBackground(), focused: appFocused() };
  const add = (w: Window | null | undefined) => {
    try {
      if (!w || w.closed || w.document.visibilityState !== "visible") return;
      out.push(...gamepadsOf(w.navigator, opts));
    } catch {
      // A window being torn down.
    }
  };
  if (typeof window !== "undefined") add(window);
  add(pip);
  return dedupeAppPads(out);
}

/** Settings › Controls › "Controller keeps playing when PS4Upload is not in front" is on, where
 *  it can work (#1078). */
function padsInBackground(): boolean {
  return useRemotePlayStore.getState().prefs.padInBackground && backgroundPadsAvailable();
}

/** A window of the app (its own or its picture-in-picture one) has the focus. */
function appFocused(): boolean {
  const has = (w: Window | null | undefined) => {
    try {
      return !!w && !w.closed && w.document.hasFocus();
    } catch {
      return false;
    }
  };
  return typeof window !== "undefined" && (has(window) || has(useRemotePlayStore.getState().pipWindow));
}

/** A controller is connected, and neither it nor anything the browser sees has motors to run. */
export function padsCannotVibrate(
  pads: ReadonlyArray<Gamepad | null> = rpGamepads(),
  browserPads: ReadonlyArray<Gamepad | null> = globalThis.navigator?.getGamepads?.() ?? [],
): boolean {
  const motors = (g: Gamepad | null) => !!(g as (Gamepad & { vibrationActuator?: unknown }) | null)?.vibrationActuator;
  return pads.some((g) => !!g?.connected) && !pads.some(motors) && !browserPads.some(motors);
}

function readPad(): PadState {
  if (rpInput.paused) return IDLE_PAD;
  const s = useRemotePlayStore.getState();
  if (!s.pictureHere) return IDLE_PAD;
  const controls = currentControls();
  // A macro's key plays the macro, not whatever button the key map gives it.
  const macroKeys = controls?.macros.length ? new Set(controls.macros.map((m) => m.key)) : null;
  const held = macroKeys ? new Set([...rpInput.held].filter((k) => !macroKeys.has(k))) : rpInput.held;
  const keys = padFromKeys(held, s.keymap);
  // A controller drives the console while you are looking at the stream, not while you use
  // another screen or another app. A picture-in-picture window is the stream on show whatever
  // has the focus: there the controller plays it while you use another app, where the system
  // gives a background window controller input at all (Chromium does; WebKit gives it only to
  // the window in front). Settings can keep it playing while another app is in front, where the
  // app reads the controller itself (#1078): rpGamepads then reads only that.
  const pip = !!s.pipWindow && !s.pipWindow.closed;
  const live = padsLive({
    mapping: rpInput.mapping,
    pip,
    onScreen: s.onScreen,
    focused: typeof document !== "undefined" && document.hasFocus(),
    background: padsInBackground(),
  });
  const read = live ? padFromGamepads(rpGamepads(), profileFor, (g) => deadzonesFor(g) ?? usualDeadzones(s.prefs.deadzone)) : IDLE_PAD;
  // A controller's own touchpad, which the Gamepad API never gives (lib/padTouchpad.ts): the same rule as its
  // buttons, and the click is the touchpad button whatever the browser reports.
  const pt = live ? padTouchState() : null;
  // Controller buttons sent as Settings › Controller buttons says (the keyboard has its own map).
  // The PS button too, where the app reads it itself (the Mac's web view can lose it).
  const own = (pt?.click ? PadButton.TOUCHPAD : 0) | (live && padPsHeld() ? PadButton.PS : 0);
  const asRead = own ? { ...read, buttons: read.buttons | own } : read;
  const mapped = remapPad(asRead, s.prefs.buttonMap);
  // Create + Options together as PS, when turned on (a controller whose own home button never
  // gets here: lib/psButton.ts).
  const pads = s.prefs.psCombo ? { ...mapped, buttons: comboToPs(mapped.buttons, true) } : mapped;
  const both = mergePads(mergePads(keys, pads), rpInput.touchPad);
  // Swipes sent by a button or a key (a controller with no touchpad). A real finger comes first.
  const now = typeof performance !== "undefined" ? performance.now() : Date.now();
  const swipe = rpSwipes.read([...swipesHeld(asRead, s.prefs.buttonMap), ...swipesFromKeys(held, s.keymap)], now);
  const merged = {
    ...both,
    // The page's own PS button (the bar's, the menu's).
    buttons: rpInput.ps ? both.buttons | PadButton.PS : both.buttons,
    touch: rpInput.touch ?? pt?.touch ?? rpInput.touchPad.touch ?? swipe,
    // A phone's motion, or a controller's this browser reads (lib/rpMotion.ts), else a
    // DualSense's the app reads with its touchpad (same rule).
    motion: (s.prefs.motion ? currentMotion() : null) ?? (live ? padMotion() : null),
  };
  // The running game's turbo, mouse aim and macros (Game panel › Controls).
  const out = applyControls(merged, controls, rpInput.held, rpControls, now);
  // The host's room shortcuts (TOUCHPAD + L1 / R1 / △) while their Play Room's view is up.
  return hostRoom.padThroughChords(out, chordKey(rpGamepads()), now);
}

/** The swipes of Settings › Controller buttons and Keyboard controls. */
const rpSwipes = new SwipePlayer();

/** The dead zone for a controller with none of its own, or null (the app's own rule). */
function usualDeadzones(dz: number | null): StickDeadzones | null {
  return dz === null ? null : { left: dz, right: dz };
}

export const useRemotePlayStore = create<RpState>((set, get) => ({
  stream: null,
  target: null,
  phase: null,
  error: null,
  stats: null,
  light: null,
  keyboard: null,
  closeKeyboard: () => set({ keyboard: null }),
  stopAsk: 0,
  passcode: null,
  answerPasscode: (digits) => {
    const st = get();
    if (st.stream?.sendPasscode(digits)) set({ passcode: null });
  },
  cancelPasscode: () => {
    get().stream?.cancelPasscode();
    set({ passcode: null });
  },
  prefs: loadRpPrefs(),
  keymap: loadKeymap(),
  onScreen: false,
  pip: null,
  pipWindow: null,
  sessionQuality: null,
  lastQuality: null,
  compare: null,
  setCompare(at) {
    set({ compare: at });
    get().stream?.setCompare(at);
  },
  pictureHere: true,
  setPictureHere(on) {
    const stream = get().stream;
    if (!on) {
      rpInput.held.clear();
      rpInput.touch = null;
      rpInput.touchPad = IDLE_PAD;
    }
    if (stream) stream.setPictureHere(on);
    else set({ pictureHere: on });
  },

  async start(t, opts) {
    const cur = get().stream;
    if (cur && cur.currentPhase !== "ended") return;
    const { prefs } = get();
    // The picture from a capture device (state/capturePicture.ts): the console is asked for the
    // lightest stream, which carries the controls and a picture to fall back to. A page joining a
    // running session asks for nothing, as always.
    const light = !opts?.attach && captureWanted(t.host);
    const quality: SessionQuality | null = light
      ? { ...(opts?.quality ?? {}), res: CAPTURE_LIGHT.res, bitrateKbps: CAPTURE_LIGHT.bitrateKbps }
      : (opts?.quality ?? null);
    if (light) {
      log.info("remote-play", "picture from a capture device: Remote Play at 720p, 30 fps, 3 Mbps");
      void import("./capturePicture").catch(() => {});
    }
    const [width, height] = (quality?.res ?? prefs.res).split("x").map(Number);
    // A page joining a running session takes what the session has (the engine says).
    const pictureHere = opts?.attach ? undefined : (quality?.pictureHere ?? prefs.pictureHere);
    // A page joining a running session asks for nothing: the session has its bitrate.
    const askedKbps = opts?.attach ? 0 : (quality?.bitrateKbps ?? prefs.bitrateKbps) || 0;
    let played = false;
    // The desktop app writes the console's rumble and light bar to a controller it has open, also
    // one plugged in after the start; it gets its own light back when the stream ends.
    const padRumble = padOutputCapable() ? new PadRumble() : undefined;
    const padLight = padOutputCapable() ? new PadLight() : undefined;
    const stream: RemotePlayStream = new RemotePlayStream({
      pictureHere,
      onPictureHere: (on) => {
        if (get().stream === stream) set({ pictureHere: on });
      },
      host: t.host,
      user: t.user,
      width,
      height,
      fps: light ? CAPTURE_LIGHT.fps : prefs.fps,
      keepAliveS: prefs.keepAliveS,
      audioBufferMs: audioBufferFor(prefs),
      lowLatency: prefs.lowLatency,
      attach: opts?.attach,
      fit: prefs.fit,
      mic: prefs.mic,
      replayS: prefs.replayS,
      picture: prefs.picture,
      decoding: prefs.decoding,
      bitrateKbps: (quality?.bitrateKbps ?? prefs.bitrateKbps) || undefined,
      onPictureOff: (why) =>
        // Nobody chose what a new install starts with: nothing to tell when a device has no time for it.
        get().prefs.picture.auto ||
        pushNotice(
          why === "lighter" ? "info" : "warn",
          why === "lighter"
            ? trStatic("rp_picture_off_lighter", "Smart upscaling takes too long on this device, so the picture uses the lighter one (FSR 1).")
            : why === "slow"
            ? trStatic("rp_picture_off_slow", "Picture tools turned off: this device could not keep up.")
            : why === "linux"
              ? trStatic(
                  "rp_picture_off_linux",
                  "Sharpen and upscaling are off: with the Linux app's safe graphics, drawing them makes the stream lag. Chrome on Linux has them.",
                )
              : trStatic("rp_picture_off_failed", "Picture tools turned off: this device has no WebGL 2."),
        ),
      rumble: () => get().prefs.rumble,
      padRumble,
      padLight,
      padStats: padOutputCapable()
        ? async () => {
            const st = await nativePadStats();
            if (st) log.info("remote-play", `controller effects at the end: ${JSON.stringify(st)}`);
            return st as Record<string, number> | null;
          }
        : undefined,
      onPhase: (p) => {
        if (get().stream !== stream) return;
        if (p === "playing") played = true;
        set({ phase: p });
        if (p === "ended") {
          noteEnded(t.host);
          padRumble?.stop();
          rpInput.held.clear();
          set({ stream: null, compare: null, light: null, keyboard: null, passcode: null, sessionQuality: null });
        }
      },
      onStats: (st) => get().stream === stream && set({ stats: st }),
      onError: (e) => {
        if (get().stream !== stream) return;
        if (refusedAtBitrate(e.code, askedKbps, played)) {
          // Once: the next try is at Auto, which never comes back here.
          played = true;
          if (get().prefs.bitrateKbps === askedKbps) get().setPrefs({ bitrateKbps: 0 });
          pushNotice(
            "warn",
            trStatic(
              "rp_bitrate_fell_back",
              "The PS4 did not start the stream at {mbps} Mbps, so Bitrate is back to Auto and the stream starts again.",
              { mbps: String(askedKbps / 1000) },
            ),
          );
          log.warn("remote-play", `no picture at ${askedKbps} kbit/s (${e.code}: ${e.detail}); starting again at Auto`);
          void import("./rpQuality")
            .then(({ useRpQualityStore }) => useRpQualityStore.getState().startAgain(t, { ...(quality ?? {}), bitrateKbps: 0 }))
            .catch(() => {});
          return;
        }
        set({ error: e });
      },
      onLight: (rgb) => get().stream === stream && set({ light: rgb }),
      onHidden: () => {
        if (get().stream !== stream) return;
        // Picture in picture is the stream on show: its window has its own keys and focus.
        const pip = get().pipWindow;
        if (pip && !pip.closed) return;
        rpInput.held.clear();
        rpInput.touch = null;
        rpInput.touchPad = IDLE_PAD;
      },
      onStopAsk: () => get().stream === stream && set({ stopAsk: get().stopAsk + 1 }),
      onKeyboard: (m) => get().stream === stream && set({ keyboard: nextKeyboard(get().keyboard, m) }),
      onPasscode: (ask) => {
        if (get().stream !== stream) return;
        set({ passcode: ask ? { ...ask, seq: (get().passcode?.seq ?? 0) + 1 } : null });
      },
      readPad,
      gamepads: rpGamepads,
    });
    stream.setVolume(rpVolume(prefs));
    set({ stream, target: t, phase: "connecting", error: null, stats: null, light: null, keyboard: null, passcode: null, sessionQuality: quality, lastQuality: opts?.attach ? get().lastQuality : quality, pictureHere: pictureHere !== false });
    await stream.start();
  },

  stopForRestart() {
    // A restart with other settings: the engine keeps friends' places through it.
    get().stream?.stop();
  },

  stop() {
    get().stream?.stop();
  },

  setPrefs(p) {
    const prefs = { ...get().prefs, ...p };
    safeSetItem(PREFS_KEY, JSON.stringify(prefs));
    set({ prefs });
    const s = get().stream;
    if (s) {
      s.setVolume(rpVolume(prefs));
      s.setAudioBuffer(audioBufferFor(prefs));
      s.setFit(prefs.fit);
      s.setReplay(prefs.replayS);
      s.setPicture(prefs.picture);
    }
  },

  setKeymap(k) {
    saveKeymap(k);
    set({ keymap: k ?? DEFAULT_KEYMAP });
  },

  setOnScreen(v) {
    set({ onScreen: v });
  },

  setPip(kind, win = null) {
    set({ pip: kind, pipWindow: kind ? win : null });
    get().stream?.setFrameWindow(kind ? win : null);
  },
}));

// The OS's game mode (lib/gameMode.ts) while a stream plays, on any screen. Off at start-up:
// nothing plays yet, and a hold a reloaded page left on is let go.
setGameMode(false);
useRemotePlayStore.subscribe((s) => setGameMode(!!s.stream && s.phase === "playing" && s.pictureHere));

// Keep the screen on while playing (a controller does not count as touching the phone). From the
// store, not a screen: the stream keeps playing in the mini player on other screens.
useRemotePlayStore.subscribe((s) => holdAwake("remote-play", !!s.stream && s.phase === "playing"));

// Controllers are the page's while there is a stream (lib/androidPadBridge).
useRemotePlayStore.subscribe((s) => setPadForwardReason("remote-play", !!s.stream && s.pictureHere));

// A DualSense's or DualShock 4's touchpad (lib/padTouchpad.ts) is read while a stream plays; each
// change sends the pad at once, like a key, so a quick tap is not lost between two frames.
setPadTouchpad(false, () => useRemotePlayStore.getState().stream?.sendPad());
useRemotePlayStore.subscribe((s) => setPadTouchpad(!!s.stream && s.phase === "playing" && s.pictureHere));

/** When this app's stream with each PS4 last ended: one just ended may still hold the PS4's slot. */
const endedAt = new Map<string, number>();
function noteEnded(host: string): void {
  endedAt.set(host, Date.now());
}

/** Whether a stream of ours with `host` ended moments ago, so its PS4 may still be busy with it. */
export function justEnded(host: string, withinMs = 60_000): boolean {
  const at = endedAt.get(host);
  return at !== undefined && Date.now() - at < withinMs;
}

/** The session the engine is running with one of the saved PS4s, if any (it outlives a reload of
 *  this page). */
export async function fetchRunningSession(): Promise<{
  host: string | null;
  /** It was told to stop and is finishing (a wake or handshake it can't cut short at once). */
  stopping?: boolean;
}> {
  for (const c of useConsolesStore.getState().consoles) {
    const s = await rpStatus(c.addr).catch(() => null);
    if (s && s.session !== "idle") return { host: c.addr, stopping: s.session === "ending" };
  }
  return { host: null };
}
