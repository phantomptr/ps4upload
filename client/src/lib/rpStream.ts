// One Remote Play stream in the app: the engine's WebSocket (api/remotePlay.ts), decoded with
// WebCodecs. H.264 pictures go to a canvas, Opus sound to the speakers (when this system's
// WebCodecs has an Opus decoder; otherwise the picture plays alone), and the controller or the
// keyboard goes back as pad states. The screen only drives it. Not tried on a PS4 yet.

import { remotePlayWsUrl } from "../api/remotePlay";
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
import { DEFAULT_KEYMAP as KEYS, IDLE_PAD, encodePad, mergePads, padFromGamepads, padFromKeys, samePad, type PadState } from "./rpPad";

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

export class RpStream {
  private ws: WebSocket | null = null;
  private video: VideoDecoder | null = null;
  private videoHeader: Uint8Array | null = null;
  private needKey = true;
  private lastKeyAsk = 0;
  private sawPicture = false;
  private audio: AudioDecoder | null = null;
  private audioCtx: AudioContext | null = null;
  private audioAt = 0;
  private soundOff = false;
  private inputTimer: ReturnType<typeof setInterval> | null = null;
  private lastPad: PadState = IDLE_PAD;
  private lastSent = 0;
  private held = new Set<string>();
  private keyboard = false;
  private closed = false;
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
    ws.onmessage = (ev) => {
      if (typeof ev.data === "string") this.onText(ev.data);
      else if (ev.data instanceof ArrayBuffer) this.onBinary(ev.data);
    };
    ws.onclose = () => {
      if (!this.closed) this.events.stage("idle");
      this.stopInput();
    };
    this.ws = ws;
    this.inputTimer = setInterval(() => this.pollInput(), INPUT_MS);
    window.addEventListener("keydown", this.onKeyDown);
    window.addEventListener("keyup", this.onKeyUp);
    window.addEventListener("blur", this.onBlur);
  }

  /** Keys drive the pad only while this is on (the stream has the focus). */
  setKeyboard(on: boolean): void {
    this.keyboard = on;
    if (!on) this.held.clear();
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
    this.sendPad(IDLE_PAD, true);
    this.stopInput();
    window.removeEventListener("keydown", this.onKeyDown);
    window.removeEventListener("keyup", this.onKeyUp);
    window.removeEventListener("blur", this.onBlur);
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
  }

  private send(data: string | ArrayBuffer): void {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) this.ws.send(data);
  }

  private stopInput(): void {
    if (this.inputTimer !== null) clearInterval(this.inputTimer);
    this.inputTimer = null;
  }

  // ------------------------------------------------------------------ From the engine

  private onText(text: string): void {
    const m = parseServerText(text);
    if (m.stage) this.events.stage(m.stage, m.error);
    if (m.rumble) this.rumble(m.rumble[0], m.rumble[1]);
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
      src.connect(ctx.destination);
      src.start(this.audioAt);
      this.audioAt += buf.duration;
    } finally {
      data.close();
    }
  }

  // ------------------------------------------------------------------ Controller

  private readonly onKeyDown = (e: KeyboardEvent): void => {
    if (!this.keyboard || e.repeat || e.metaKey || e.ctrlKey || e.altKey) return;
    if (!(e.code in KEYS)) return;
    e.preventDefault();
    this.held.add(e.code);
  };

  private readonly onKeyUp = (e: KeyboardEvent): void => {
    if (this.held.delete(e.code)) e.preventDefault();
  };

  private readonly onBlur = (): void => {
    this.held.clear();
  };

  private pollInput(): void {
    const pads = typeof navigator.getGamepads === "function" ? Array.from(navigator.getGamepads()) : [];
    const p = mergePads(padFromGamepads(pads), padFromKeys(this.held));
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
