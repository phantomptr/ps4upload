// What the engine's Remote Play WebSocket sends (API.md, "Remote Play"): binary records
// `[u8 kind][u8 flags][u64 BE engine µs][payload]` and JSON text lines. Pure, for tests.

export const KIND_VIDEO_HEADER = 0;
export const KIND_VIDEO = 1;
export const KIND_AUDIO_HEADER = 3;
export const KIND_AUDIO = 4;
export const FLAG_KEYFRAME = 1;
export const RECORD_HEADER = 10;

export interface RpRecord {
  kind: number;
  keyframe: boolean;
  /** When the engine had it, µs from the session's start. */
  micros: number;
  payload: Uint8Array;
}

/** One binary record, or null when it is too short to be one. */
export function parseRecord(data: ArrayBuffer | Uint8Array): RpRecord | null {
  const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
  if (bytes.length < RECORD_HEADER) return null;
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return {
    kind: bytes[0],
    keyframe: (bytes[1] & FLAG_KEYFRAME) !== 0,
    // Two halves rather than a BigInt read: old WebViews have no BigInt.
    micros: v.getUint32(2, false) * 2 ** 32 + v.getUint32(6, false),
    payload: bytes.subarray(RECORD_HEADER),
  };
}

/** `avc1.PPCCLL` from the SPS in an Annex-B header; a common profile when there is no SPS. */
export function avcCodecString(header: Uint8Array): string {
  for (let i = 0; i + 6 < header.length; i++) {
    if (header[i] === 0 && header[i + 1] === 0 && header[i + 2] === 1 && (header[i + 3] & 0x1f) === 7) {
      const h = (b: number) => b.toString(16).padStart(2, "0");
      return `avc1.${h(header[i + 4])}${h(header[i + 5])}${h(header[i + 6])}`;
    }
  }
  return "avc1.4d4028";
}

/** True when an Annex-B H.264 access unit holds an IDR picture. */
export function isKeyframe(au: Uint8Array): boolean {
  for (let i = 0; i + 3 < au.length; i++) {
    if (au[i] !== 0 || au[i + 1] !== 0 || au[i + 2] !== 1) continue;
    const t = au[i + 3] & 0x1f;
    if (t === 5) return true;
    if (t === 1) return false;
  }
  return false;
}

/** The parameter sets and the picture in one buffer: a decoder starting at a keyframe needs both. */
export function withHeader(header: Uint8Array | null, au: Uint8Array): Uint8Array {
  if (!header || header.length === 0) return au;
  const out = new Uint8Array(header.length + au.length);
  out.set(header, 0);
  out.set(au, header.length);
  return out;
}

export interface AudioHeader {
  channels: number;
  bits: number;
  rate: number;
  frameSize: number;
}

/** The 14-byte audio header (channels, bits, rate BE, frame size BE). */
export function parseAudioHeader(b: Uint8Array): AudioHeader | null {
  if (b.length < 14) return null;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const h = { channels: b[0], bits: b[1], rate: v.getUint32(2, false), frameSize: v.getUint32(6, false) };
  if (!h.channels || !h.rate) return null;
  return h;
}

export type RpStage = "idle" | "starting" | "waking" | "passcode" | "streaming" | "ending";

/** One JSON line from the engine. */
export interface RpServerText {
  stage?: RpStage;
  error?: string;
  /** With stage "passcode": the last passcode sent was wrong. */
  retry?: boolean;
  /** With stage "passcode": how long the PS4 waits for it, in seconds. */
  waitS?: number;
  rumble?: [number, number];
  light?: [number, number, number];
  stats?: Record<string, unknown>;
  pong?: number;
  /** The PS4's on-screen keyboard opened, changed or closed (lib/rpKeyboard.ts). */
  keyboard?: { open?: boolean; text?: string };
  /** A request for the picture shown (lib/rpSnapshot.ts reads it). */
  snapshot?: unknown;
}

const STAGES: readonly string[] = ["idle", "starting", "waking", "passcode", "streaming", "ending"];

function bytes(v: unknown, n: number): number[] | null {
  if (!Array.isArray(v) || v.length !== n) return null;
  return v.every((x) => typeof x === "number" && x >= 0 && x <= 255) ? (v as number[]) : null;
}

export function parseServerText(text: string): RpServerText {
  let j: unknown;
  try {
    j = JSON.parse(text);
  } catch {
    return {};
  }
  if (!j || typeof j !== "object" || Array.isArray(j)) return {};
  const o = j as Record<string, unknown>;
  const out: RpServerText = {};
  if (typeof o.stage === "string" && STAGES.includes(o.stage)) out.stage = o.stage as RpStage;
  if (typeof o.error === "string" && o.error) out.error = o.error;
  if (out.stage === "passcode") {
    out.retry = o.retry === true;
    if (typeof o.wait_s === "number" && Number.isFinite(o.wait_s)) out.waitS = o.wait_s;
  }
  const r = bytes(o.rumble, 2);
  if (r) out.rumble = [r[0], r[1]];
  const l = bytes(o.light, 3);
  if (l) out.light = [l[0], l[1], l[2]];
  if (o.stats && typeof o.stats === "object" && !Array.isArray(o.stats)) out.stats = o.stats as Record<string, unknown>;
  if (typeof o.pong === "number") out.pong = o.pong;
  if (o.keyboard && typeof o.keyboard === "object" && !Array.isArray(o.keyboard)) {
    const k = o.keyboard as Record<string, unknown>;
    const kb: { open?: boolean; text?: string } = {};
    if (typeof k.open === "boolean") kb.open = k.open;
    if (typeof k.text === "string") kb.text = k.text;
    out.keyboard = kb;
  }
  if (o.snapshot !== undefined) out.snapshot = o.snapshot;
  return out;
}
