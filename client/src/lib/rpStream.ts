// One Remote Play stream in the app: the engine's WebSocket (api/remotePlay.ts), decoded with
// WebCodecs. H.264 pictures go to a canvas, Opus sound to the speakers (when this system's
// WebCodecs has an Opus decoder; otherwise the picture plays alone), and the controller, the
// keyboard or the mouse on the picture (the touch pad) goes back as pad states, after the user's
// button map and dead zone (lib/rpControllerPrefs.ts). It also answers the PS4's passcode request
// and types into its on-screen keyboard (the screen shows the boxes), and gives the picture to a
// script that asks (lib/rpSnapshot.ts). The screen only drives it. Not tried on a PS4 yet.

import { remotePlayWsUrl } from "../api/remotePlay";
import { padTouch } from "./androidPadTouch";
import { gamepadsOf } from "./nativePad";
import { remapPad } from "./rpButtonMap";
import { DEFAULT_CONTROLLER_PREFS, type ControllerPrefs } from "./rpControllerPrefs";
import { parseSnapshotRequest, takeSnapshot } from "./rpSnapshot";
import {
  KIND_AUDIO,
  KIND_AUDIO_HEADER,
  KIND_VIDEO,
  KIND_VIDEO_HEADER,
  avcCodecString,
  parseAudioHeader,
  parseRecord,
  parseServerText,
  withHeader,
  type AudioHeader,
  type RpStage,
} from "./rpFrames";
import type { ClipSource } from "./rpClip";
import { MouseAim } from "./rpMouse";
import { currentMotion, phoneMotionAvailable, reopenMotionControllers, setPhoneMotion } from "./rpMotion";
import { MicCapture, micRecord } from "./rpMic";
import { DEFAULT_KEYMAP, IDLE_PAD, PadButton, clampAxis, encodePad, mergePads, padFromGamepads, padFromKeys, samePad, type KeyAction, type PadState } from "./rpPad";

/** How often the controller is read. */
const INPUT_MS = 8;
/** Even with nothing changing, the pad state goes out this often (a lost message heals). */
const INPUT_REPEAT_MS = 500;
/** More pictures than this waiting for the decoder: skip to the next keyframe. */
const DECODE_BACKLOG = 6;
/** Ask the engine for a keyframe at most this often. */
const KEYFRAME_ASK_MS = 500;
/** Sound is played this far ahead; further behind than LATE it starts over. */
const AUDIO_LEAD_S = 0.06;
const AUDIO_LATE_S = 0.3;

export interface RpStreamEvents {
  stage(stage: RpStage, error?: string): void;
  /** The PS4 asks for the user's sign-in passcode (`retry`: the last one was wrong). */
  passcode?(retry: boolean, waitS: number | undefined): void;
  /** The PS4's on-screen keyboard opened, changed or closed. */
  keyboard?(msg: { open?: boolean; text?: string }): void;
  /** The first picture is on the canvas. */
  picture?(width: number, height: number): void;
  /** Sound can't be played here (no Opus decoder): the picture plays alone. */
  noSound?(): void;
  /** The picture can't be decoded here. */
  noVideo?(why: string): void;
}

/** This system can show a stream at all (WebSocket and a WebCodecs video decoder). */
export function canDecodeVideo(): boolean {
  return typeof WebSocket !== "undefined" && typeof VideoDecoder !== "undefined";
}

type Rumbler = { playEffect?: (kind: string, p: Record<string, number>) => Promise<unknown> };

/** The host's Play Together chat and voice on this socket (lib/room/hostRoom registers it): text
 *  and binary messages that are the room's go there, and it may send on the socket. */
export interface RoomTap {
  text(t: string): boolean;
  binary(d: ArrayBuffer): boolean;
  attach(ws: WebSocket | null): void;
}
let roomTap: RoomTap | null = null;
let roomWs: WebSocket | null = null;
export function setRoomTap(t: RoomTap | null): void {
  roomTap = t;
  if (t && roomWs && roomWs.readyState === WebSocket.OPEN) t.attach(roomWs);
}

export class RpStream {
  private ws: WebSocket | null = null;
  private video: VideoDecoder | null = null;
  private videoHeader: Uint8Array | null = null;
  private needKey = true;
  private lastKeyAsk = 0;
  private sawPicture = false;
  private audio: AudioDecoder | null = null;
  private audioCtx: AudioContext | null = null;
  private gain: GainNode | null = null;
  /** The sound before the volume: what a clip records (lib/rpClip.ts), whatever the volume. */
  private mix: GainNode | null = null;
  private volume = 1;
  private audioAt = 0;
  private soundOff = false;
  private inputTimer: ReturnType<typeof setInterval> | null = null;
  private lastPad: PadState = IDLE_PAD;
  private lastSent = 0;
  private held = new Set<string>();
  private keyboard = false;
  private closed = false;
  private prefs: ControllerPrefs = DEFAULT_CONTROLLER_PREFS;
  /** Why the pad is held idle now (a passcode or keyboard box is open). */
  private paused = new Set<string>();
  private touch: [number, number] | null = null;
  /** What the on-screen controller holds, and the bar's PS button. */
  private screenPad: PadState = IDLE_PAD;
  /** Which key does what (lib/rpKeymap.ts, Settings › Controls). */
  private keymap: Record<string, KeyAction> = DEFAULT_KEYMAP;
  private psHeld = false;
  /** Mouse aim (prefs.mouseAim): movement while the pointer is locked to the picture. */
  private readonly aim = new MouseAim();
  private aimButtons = 0;
  private touchPress = false;
  /** Pictures drawn so far, when the last one was, and who waits for the next. */
  private frameSeq = 0;
  private frameAt = 0;
  private frameWaiters: Array<() => void> = [];
  /** When each picture of the last second was drawn (performance.now()). */
  private drawnAt: number[] = [];
  private pipVideo: HTMLVideoElement | null = null;
  private readonly ctx2d: CanvasRenderingContext2D | null;

  constructor(
    addr: string,
    private readonly canvas: HTMLCanvasElement,
    private readonly events: RpStreamEvents,
    private readonly wsUrl: string = remotePlayWsUrl(addr),
  ) {
    this.ctx2d = canvas.getContext("2d");
  }

  /** Attach to the engine's session with this PS4 (started with rpStart). */
  open(): void {
    if (!canDecodeVideo()) {
      this.events.noVideo?.("no_decoder");
      return;
    }
    const ws = new WebSocket(this.wsUrl);
    ws.binaryType = "arraybuffer";
    ws.onopen = () => {
      roomWs = ws;
      roomTap?.attach(ws);
    };
    ws.onmessage = (ev) => {
      if (typeof ev.data === "string") {
        if (roomTap?.text(ev.data)) return;
        this.onText(ev.data);
      } else if (ev.data instanceof ArrayBuffer) {
        if (roomTap?.binary(ev.data)) return;
        this.onBinary(ev.data);
      }
    };
    ws.onclose = () => {
      if (roomWs === ws) {
        roomWs = null;
        roomTap?.attach(null);
      }
      if (!this.closed) this.events.stage("idle");
      this.stopInput();
    };
    this.ws = ws;
    this.inputTimer = setInterval(() => this.pollInput(), INPUT_MS);
    this.useMotion(this.prefs.motion);
    window.addEventListener("keydown", this.onKeyDown);
    window.addEventListener("keyup", this.onKeyUp);
    window.addEventListener("blur", this.onBlur);
    window.addEventListener("mousemove", this.onMouseMove);
    window.addEventListener("mousedown", this.onMouseButton);
    window.addEventListener("mouseup", this.onMouseButton);
    document.addEventListener("pointerlockchange", this.onLockChange);
  }

  /** Keys drive the pad only while this is on (the stream has the focus). */
  /** The microphone, while on (a session started with mic). */
  private mic: MicCapture | null = null;

  /** Turns this computer's microphone on or off for the PS4 (voice chat). */
  async setMic(on: boolean): Promise<void> {
    if (on && !this.mic) {
      const m = new MicCapture((p) => this.send(micRecord(p)));
      this.mic = m;
      try {
        if (!(await m.start())) return;
      } catch (e) {
        m.stop();
        if (this.mic === m) this.mic = null;
        throw e;
      }
      this.send(JSON.stringify({ mic: true }));
    } else if (!on && this.mic) {
      this.send(JSON.stringify({ mic: false }));
      this.mic.stop();
      this.mic = null;
    }
  }

  /** The stream's sound, 0 (off) to 1 (as the PS4 sends it). */
  setVolume(v: number): void {
    this.volume = Math.min(1, Math.max(0, v));
    if (this.gain) this.gain.gain.value = this.volume;
  }

  /** Pictures drawn per second over the last second or so (0 before the first ones). */
  framesPerSecond(): number {
    const now = performance.now();
    while (this.drawnAt.length > 0 && now - this.drawnAt[0] > 1000) this.drawnAt.shift();
    return this.drawnAt.length;
  }

  setKeyboard(on: boolean): void {
    this.keyboard = on;
    if (!on) this.held.clear();
  }

  /** The user's controller settings (dead zone, button map, mouse as touch pad). */
  setControllerPrefs(p: ControllerPrefs): void {
    this.prefs = p;
    if (!p.mouseTouchpad) this.setTouch(null, false);
    this.aim.setSensitivity(p.mouseSensitivity);
    if (!p.mouseAim && document.pointerLockElement === this.canvas) void Promise.resolve(document.exitPointerLock?.()).catch(() => undefined);
    if (this.inputTimer !== null) this.useMotion(p.motion);
  }

  /** Instant replay on with this window (seconds) or off (0), for the running session. */
  setReplay(seconds: number): void {
    this.send(JSON.stringify({ replay_s: seconds }));
  }

  /** The controller's motion sensors while motion is on: a controller this browser may read
   *  (WebHID), and a phone's own sensors. */
  private useMotion(on: boolean): void {
    setPhoneMotion(on && phoneMotionAvailable());
    if (on) void reopenMotionControllers();
  }

  /** Hold the pad idle while `reason` is on (a box over the picture takes the keys). */
  pauseInput(reason: string, on: boolean): void {
    if (on) {
      this.paused.add(reason);
      this.held.clear();
    } else this.paused.delete(reason);
  }

  /** The on-screen controller's pad (screens/TouchControls.tsx), sent with the controller's and
   *  the keys' and sent at once. */
  setScreenPad(p: PadState): void {
    this.screenPad = p;
    this.pollInput();
  }

  /** The keyboard map: which key does what on the pad. Keys held now are let go. */
  setKeymap(k: Record<string, KeyAction>): void {
    this.keymap = k;
    this.held.clear();
  }

  /** The stream bar's PS button: held down while `down` (screens/PsButton.tsx). */
  setPs(down: boolean): void {
    this.psHeld = down;
    this.pollInput();
  }

  /** A finger on the touch pad (null: lifted), and whether the pad is pressed. */
  setTouch(point: [number, number] | null, press: boolean): void {
    this.touch = point;
    this.touchPress = press;
  }

  /** The user's sign-in passcode, when the PS4 asked for it. Sent on, never kept. */
  answerPasscode(digits: string): void {
    this.send(JSON.stringify({ passcode: digits }));
  }

  /** The user would rather not enter the passcode: the start ends. */
  cancelPasscode(): void {
    this.send(JSON.stringify({ passcode_cancel: true }));
  }

  /** The whole text for the PS4's on-screen keyboard field. */
  keyboardText(text: string): void {
    this.send(JSON.stringify({ keyboard_text: text }));
  }

  /** Done (Enter) or cancel (Esc) on the PS4's on-screen keyboard. */
  keyboardDone(accept: boolean): void {
    this.send(JSON.stringify(accept ? { keyboard_accept: true } : { keyboard_reject: true }));
  }

  /** The picture shown now, as PNG; null before the first one. */
  grab(): Promise<Blob | null> {
    if (this.frameSeq === 0) return Promise.resolve(null);
    return new Promise((resolve) => {
      try {
        this.canvas.toBlob((b) => resolve(b), "image/png");
      } catch {
        resolve(null);
      }
    });
  }

  /** This system can show the picture in a small window over other apps. */
  static canPictureInPicture(): boolean {
    return (
      typeof document !== "undefined" &&
      document.pictureInPictureEnabled === true &&
      typeof HTMLCanvasElement !== "undefined" &&
      typeof HTMLCanvasElement.prototype.captureStream === "function"
    );
  }

  /** Show the picture in a small window over other apps (or close that window). */
  async togglePictureInPicture(): Promise<boolean> {
    if (document.pictureInPictureElement) {
      await document.exitPictureInPicture();
      return false;
    }
    if (!RpStream.canPictureInPicture()) return false;
    let v = this.pipVideo;
    if (!v) {
      v = document.createElement("video");
      v.muted = true;
      v.playsInline = true;
      v.srcObject = this.canvas.captureStream(60);
      this.pipVideo = v;
    }
    await v.play();
    await v.requestPictureInPicture();
    return true;
  }

  /** The picture and sound for a clip (lib/rpClip.ts ClipRecorder): the canvas as it is drawn,
   *  and the PS4's sound before the volume. Null where the canvas can't be recorded. */
  clipSource(): ClipSource | null {
    if (typeof this.canvas.captureStream !== "function") return null;
    const stream = this.canvas.captureStream(60);
    const ctx = this.audioCtx;
    const mix = this.mix;
    let sound: MediaStreamAudioDestinationNode | null = null;
    if (ctx && mix && typeof ctx.createMediaStreamDestination === "function") {
      sound = ctx.createMediaStreamDestination();
      mix.connect(sound);
      for (const t of sound.stream.getAudioTracks()) stream.addTrack(t);
    }
    return {
      stream,
      release: () => {
        for (const t of stream.getTracks()) t.stop();
        if (sound) {
          try {
            mix?.disconnect(sound);
          } catch {
            // Already gone with the stream's sound.
          }
        }
      },
    };
  }

  /** Ask the engine to end the session. */
  stopSession(): void {
    this.send(JSON.stringify({ stop: true }));
  }

  /** Detach: the pad is let go and everything here is closed; the session keeps running until
   *  stopped. */
  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.mic?.stop();
    this.mic = null;
    this.sendPad(IDLE_PAD, true);
    this.stopInput();
    window.removeEventListener("keydown", this.onKeyDown);
    window.removeEventListener("keyup", this.onKeyUp);
    window.removeEventListener("blur", this.onBlur);
    window.removeEventListener("mousemove", this.onMouseMove);
    window.removeEventListener("mousedown", this.onMouseButton);
    window.removeEventListener("mouseup", this.onMouseButton);
    document.removeEventListener("pointerlockchange", this.onLockChange);
    if (document.pointerLockElement === this.canvas) void Promise.resolve(document.exitPointerLock?.()).catch(() => undefined);
    try {
      this.ws?.close();
    } catch {
      // Already closed.
    }
    this.ws = null;
    for (const d of [this.video, this.audio]) {
      try {
        if (d && d.state !== "closed") d.close();
      } catch {
        // Already closed.
      }
    }
    this.video = null;
    this.audio = null;
    void this.audioCtx?.close().catch(() => undefined);
    this.audioCtx = null;
    if (this.pipVideo) {
      if (document.pictureInPictureElement === this.pipVideo) void document.exitPictureInPicture().catch(() => undefined);
      this.pipVideo.srcObject = null;
      this.pipVideo = null;
    }
    for (const w of this.frameWaiters.splice(0)) w();
  }

  private send(data: string | ArrayBuffer): void {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) this.ws.send(data);
  }

  private stopInput(): void {
    if (this.inputTimer !== null) clearInterval(this.inputTimer);
    this.inputTimer = null;
    setPhoneMotion(false);
  }

  // ------------------------------------------------------------------ From the engine

  private onText(text: string): void {
    const m = parseServerText(text);
    if (m.stage === "passcode") this.events.passcode?.(m.retry === true, m.waitS);
    if (m.stage) this.events.stage(m.stage, m.error);
    if (m.rumble) this.rumble(m.rumble[0], m.rumble[1]);
    if (m.keyboard) this.events.keyboard?.(m.keyboard);
    if (m.snapshot !== undefined) void this.answerSnapshot(m.snapshot);
  }

  /** A script asked for the picture shown (engine rp_auto.rs): read it off the canvas. */
  private async answerSnapshot(v: unknown): Promise<void> {
    const req = parseSnapshotRequest(v);
    if (!req) return;
    const reply = await takeSnapshot(req, {
      canvas: this.canvas,
      frameSeq: () => this.frameSeq,
      frameAt: () => this.frameAt,
      waitForFrame: (seq, ms) =>
        new Promise((resolve) => {
          if (this.frameSeq > seq) return resolve(true);
          const t = setTimeout(() => {
            this.frameWaiters = this.frameWaiters.filter((w) => w !== done);
            resolve(false);
          }, ms);
          const done = () => {
            clearTimeout(t);
            resolve(this.frameSeq > seq);
          };
          this.frameWaiters.push(done);
        }),
    });
    this.send(reply.buffer);
  }

  private onBinary(data: ArrayBuffer): void {
    const r = parseRecord(data);
    if (!r) return;
    switch (r.kind) {
      case KIND_VIDEO_HEADER:
        this.videoHeader = r.payload.slice();
        this.configureVideo();
        break;
      case KIND_VIDEO:
        this.decodeVideo(r.payload, r.keyframe, r.micros);
        break;
      case KIND_AUDIO_HEADER: {
        const h = parseAudioHeader(r.payload);
        if (h) void this.configureAudio(h);
        break;
      }
      case KIND_AUDIO:
        this.decodeAudio(r.payload, r.micros);
        break;
    }
  }

  // ------------------------------------------------------------------ Picture

  private askKeyframe(): void {
    const now = performance.now();
    if (now - this.lastKeyAsk < KEYFRAME_ASK_MS) return;
    this.lastKeyAsk = now;
    this.send(JSON.stringify({ keyframe: true }));
  }

  private configureVideo(): void {
    if (!this.videoHeader) return;
    if (!this.video || this.video.state === "closed") {
      this.video = new VideoDecoder({
        output: (frame) => this.draw(frame),
        error: () => {
          // A decoder error closes it: start over at the next keyframe.
          this.video = null;
          this.needKey = true;
          this.configureVideo();
          this.askKeyframe();
        },
      });
    }
    try {
      // No description: the parameter sets travel in the stream (Annex-B).
      this.video.configure({ codec: avcCodecString(this.videoHeader), optimizeForLatency: true });
    } catch (e) {
      this.events.noVideo?.(e instanceof Error ? e.message : String(e));
      return;
    }
    this.needKey = true;
    this.askKeyframe();
  }

  private decodeVideo(au: Uint8Array, keyframe: boolean, micros: number): void {
    if (!this.video || this.video.state !== "configured") {
      if (this.videoHeader) this.configureVideo();
      return;
    }
    if (this.video.decodeQueueSize > DECODE_BACKLOG) this.needKey = true;
    if (this.needKey && !keyframe) {
      this.askKeyframe();
      return;
    }
    try {
      this.video.decode(
        new EncodedVideoChunk({
          type: keyframe ? "key" : "delta",
          timestamp: micros,
          data: keyframe ? withHeader(this.videoHeader, au) : au,
        }),
      );
      if (keyframe) this.needKey = false;
    } catch {
      this.needKey = true;
      this.askKeyframe();
    }
  }

  private draw(frame: VideoFrame): void {
    try {
      const w = frame.displayWidth;
      const h = frame.displayHeight;
      if (this.canvas.width !== w || this.canvas.height !== h) {
        this.canvas.width = w;
        this.canvas.height = h;
      }
      this.ctx2d?.drawImage(frame, 0, 0, w, h);
      this.drawnAt.push(performance.now());
      if (this.drawnAt.length > 240) this.drawnAt.splice(0, this.drawnAt.length - 240);
      this.frameSeq += 1;
      this.frameAt = Date.now();
      if (this.frameWaiters.length) for (const wake of this.frameWaiters.splice(0)) wake();
      if (!this.sawPicture) {
        this.sawPicture = true;
        this.events.picture?.(w, h);
      }
    } finally {
      frame.close();
    }
  }

  // ------------------------------------------------------------------ Sound

  private async configureAudio(h: AudioHeader): Promise<void> {
    if (this.soundOff || this.audio) return;
    const cfg: AudioDecoderConfig = { codec: "opus", sampleRate: h.rate, numberOfChannels: h.channels };
    let ok = false;
    try {
      ok = typeof AudioDecoder !== "undefined" && !!(await AudioDecoder.isConfigSupported(cfg)).supported;
    } catch {
      // Not supported here.
    }
    if (!ok || this.closed) {
      this.soundOff = true;
      if (!this.closed) this.events.noSound?.();
      return;
    }
    this.audioCtx = new AudioContext({ sampleRate: h.rate, latencyHint: "interactive" });
    this.gain = this.audioCtx.createGain();
    this.gain.gain.value = this.volume;
    this.gain.connect(this.audioCtx.destination);
    this.mix = this.audioCtx.createGain();
    this.mix.connect(this.gain);
    this.audio = new AudioDecoder({
      output: (data) => this.play(data),
      error: () => {
        this.audio = null;
        this.soundOff = true;
        this.events.noSound?.();
      },
    });
    this.audio.configure(cfg);
  }

  private decodeAudio(packet: Uint8Array, micros: number): void {
    if (!this.audio || this.audio.state !== "configured") return;
    try {
      this.audio.decode(new EncodedAudioChunk({ type: "key", timestamp: micros, data: packet }));
    } catch {
      // One bad packet: skip it.
    }
  }

  private play(data: AudioData): void {
    const ctx = this.audioCtx;
    try {
      if (!ctx) return;
      const n = data.numberOfFrames;
      const buf = ctx.createBuffer(data.numberOfChannels, n, data.sampleRate);
      for (let c = 0; c < data.numberOfChannels; c++) {
        const plane = new Float32Array(n);
        data.copyTo(plane, { planeIndex: c, format: "f32-planar" });
        buf.copyToChannel(plane, c);
      }
      const now = ctx.currentTime;
      if (this.audioAt < now || this.audioAt > now + AUDIO_LATE_S) this.audioAt = now + AUDIO_LEAD_S;
      const src = ctx.createBufferSource();
      src.buffer = buf;
      src.connect(this.mix ?? this.gain ?? ctx.destination);
      src.start(this.audioAt);
      this.audioAt += buf.duration;
    } finally {
      data.close();
    }
  }

  // ------------------------------------------------------------------ Controller

  private readonly onKeyDown = (e: KeyboardEvent): void => {
    if (!this.keyboard || this.paused.size > 0 || e.repeat || e.metaKey || e.ctrlKey || e.altKey) return;
    if (!(e.code in this.keymap)) return;
    e.preventDefault();
    this.held.add(e.code);
  };

  private readonly onKeyUp = (e: KeyboardEvent): void => {
    if (this.held.delete(e.code)) e.preventDefault();
  };

  private readonly onBlur = (): void => {
    this.held.clear();
    this.aimButtons = 0;
    this.aim.reset();
  };

  /** Mouse aim: the movement and buttons while the pointer is locked to the picture. */
  private readonly onMouseMove = (e: MouseEvent): void => {
    if (this.prefs.mouseAim && document.pointerLockElement === this.canvas) this.aim.move(e.movementX, e.movementY);
  };
  private readonly onMouseButton = (e: MouseEvent): void => {
    if (!this.prefs.mouseAim || document.pointerLockElement !== this.canvas) return;
    const bit = e.button === 0 ? 1 : e.button === 2 ? 2 : 0;
    if (!bit) return;
    e.preventDefault();
    this.aimButtons = e.type === "mousedown" ? this.aimButtons | bit : this.aimButtons & ~bit;
  };
  private readonly onLockChange = (): void => {
    if (document.pointerLockElement !== this.canvas) {
      this.aimButtons = 0;
      this.aim.reset();
    }
  };

  /** Mouse aim: locks the pointer to the picture (a click on it, while mouse aim is on). */
  lockPointer(): void {
    if (!this.prefs.mouseAim || document.pointerLockElement === this.canvas) return;
    void Promise.resolve(this.canvas.requestPointerLock?.()).catch(() => undefined);
  }

  private pollInput(): void {
    if (this.paused.size > 0) {
      this.sendPad(IDLE_PAD, false);
      return;
    }
    const pads = gamepadsOf(navigator);
    const fromPads = remapPad(padFromGamepads(pads, this.prefs.deadzone), this.prefs.buttonMap);
    const p = mergePads(mergePads(fromPads, padFromKeys(this.held, this.keymap)), this.screenPad);
    if (this.psHeld) p.buttons |= PadButton.PS;
    if (this.prefs.mouseAim && document.pointerLockElement === this.canvas) {
      const [rx, ry] = this.aim.stick();
      p.rx = clampAxis(p.rx + rx);
      p.ry = clampAxis(p.ry + ry);
      if (this.aimButtons & 1) p.r2 = 255;
      if (this.aimButtons & 2) p.l2 = 255;
    }
    if (this.prefs.mouseTouchpad && (this.touch || this.touchPress)) {
      p.touch = p.touch ?? this.touch;
      if (this.touchPress) p.buttons |= PadButton.TOUCHPAD;
    }
    // A DualShock 4's own touchpad on Android.
    const pad = padTouch();
    if (pad.touch) p.touch = p.touch ?? pad.touch;
    if (pad.click) p.buttons |= PadButton.TOUCHPAD;
    if (this.prefs.motion) p.motion = currentMotion();
    this.sendPad(p, false);
  }

  private sendPad(p: PadState, force: boolean): void {
    const now = performance.now();
    if (!force && samePad(p, this.lastPad) && now - this.lastSent < INPUT_REPEAT_MS) return;
    this.lastPad = p;
    this.lastSent = now;
    this.send(encodePad(p));
  }

  private rumble(strong: number, weak: number): void {
    if (typeof navigator.getGamepads !== "function") return;
    for (const g of navigator.getGamepads()) {
      const act = (g as unknown as { vibrationActuator?: Rumbler } | null)?.vibrationActuator;
      if (!act?.playEffect) continue;
      void act
        .playEffect("dual-rumble", { duration: 250, startDelay: 0, strongMagnitude: strong / 255, weakMagnitude: weak / 255 })
        .catch(() => undefined);
    }
  }
}
