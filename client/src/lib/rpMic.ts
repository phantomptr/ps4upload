/**
 * Remote Play's microphone (voice chat), as the sibling app's: this computer's microphone,
 * encoded to Opus in the page and sent to the engine as `['M'][packet]` records over the stream's
 * WebSocket. The console takes 48 kHz stereo, 10 ms frames and 40-byte packets (32 kb/s, constant
 * bitrate): the engine's protocol code (ps4upload-rp mic.rs, from chiaki-ng) drops any other size.
 * Needs WebCodecs' AudioEncoder; not tried on a PS4 yet.
 */

/** Opus as the console takes it. */
export const MIC_CONFIG = {
  codec: "opus",
  sampleRate: 48000,
  numberOfChannels: 2,
  bitrate: 32000,
  bitrateMode: "constant",
  opus: { frameDuration: 10000, complexity: 5, application: "lowdelay" },
} as const;

/** The record the engine takes: 'M' then one Opus packet. */
export function micRecord(packet: Uint8Array): ArrayBuffer {
  const out = new Uint8Array(packet.length + 1);
  out[0] = 0x4d;
  out.set(packet, 1);
  return out.buffer;
}

/** Whether this browser can encode the microphone. */
export function canUseMic(): boolean {
  return (
    typeof navigator !== "undefined" &&
    !!navigator.mediaDevices?.getUserMedia &&
    typeof (globalThis as { AudioEncoder?: unknown }).AudioEncoder === "function" &&
    typeof AudioContext !== "undefined"
  );
}

interface EncoderLike {
  configure(c: unknown): void;
  encode(d: AudioData): void;
  close(): void;
  state: string;
}

/** The microphone, running: stop() lets it go. */
export class MicCapture {
  private stream: MediaStream | null = null;
  private ctx: AudioContext | null = null;
  private node: ScriptProcessorNode | null = null;
  private encoder: EncoderLike | null = null;
  private ts = 0;
  private stopped = false;

  constructor(private readonly onPacket: (packet: Uint8Array) => void) {}

  /** Turns the microphone on (false: stopped while the system still asked about it). */
  async start(): Promise<boolean> {
    const stream = await navigator.mediaDevices.getUserMedia({
      audio: { channelCount: 2, sampleRate: 48000, echoCancellation: true, noiseSuppression: true },
    });
    if (this.stopped) {
      for (const t of stream.getTracks()) t.stop();
      return false;
    }
    this.stream = stream;
    const Enc = (globalThis as unknown as { AudioEncoder: new (i: unknown) => EncoderLike }).AudioEncoder;
    this.encoder = new Enc({
      output: (chunk: { byteLength: number; copyTo: (d: Uint8Array) => void }) => {
        const b = new Uint8Array(chunk.byteLength);
        chunk.copyTo(b);
        this.onPacket(b);
      },
      error: () => this.stop(),
    });
    this.encoder.configure(MIC_CONFIG);
    this.ctx = new AudioContext({ sampleRate: 48000 });
    const src = this.ctx.createMediaStreamSource(this.stream);
    // 480 samples is not a ScriptProcessor size: 512-sample blocks, the encoder makes 10 ms
    // frames of its own from them.
    this.node = this.ctx.createScriptProcessor(512, 2, 2);
    this.node.onaudioprocess = (e) => {
      const enc = this.encoder;
      if (!enc || enc.state !== "configured") return;
      const n = e.inputBuffer.length;
      const left = e.inputBuffer.getChannelData(0);
      const right = e.inputBuffer.numberOfChannels > 1 ? e.inputBuffer.getChannelData(1) : left;
      const planar = new Float32Array(n * 2);
      planar.set(left, 0);
      planar.set(right, n);
      const data = new AudioData({
        format: "f32-planar",
        sampleRate: 48000,
        numberOfFrames: n,
        numberOfChannels: 2,
        timestamp: this.ts,
        data: planar,
      });
      this.ts += Math.round((n / 48000) * 1e6);
      try {
        enc.encode(data);
      } finally {
        data.close();
      }
    };
    src.connect(this.node);
    // A ScriptProcessor only runs while connected to an output: a silent gain keeps it quiet.
    const mute = this.ctx.createGain();
    mute.gain.value = 0;
    this.node.connect(mute);
    mute.connect(this.ctx.destination);
    return true;
  }

  stop(): void {
    this.stopped = true;
    this.node?.disconnect();
    this.node = null;
    void this.ctx?.close().catch(() => undefined);
    this.ctx = null;
    try {
      if (this.encoder && this.encoder.state !== "closed") this.encoder.close();
    } catch {
      // Already closed.
    }
    this.encoder = null;
    for (const t of this.stream?.getTracks() ?? []) t.stop();
    this.stream = null;
  }
}
