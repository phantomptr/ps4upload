// Instant replay: the engine keeps the last seconds of the stream as the PS4 sent them (engine
// rp_replay.rs); this turns a snapshot of them into an MP4. The PS4's H.264 goes in as it came
// (never re-encoded). The sound is turned into AAC where this device can encode it (Apple's
// Photos takes no Opus); elsewhere the Opus goes in as is. Not tried on a PS4 yet.

import {
  AudioSample,
  AudioSampleSource,
  BufferTarget,
  EncodedAudioPacketSource,
  EncodedPacket,
  EncodedVideoPacketSource,
  Mp4OutputFormat,
  Output,
  canEncodeAudio,
} from "mediabunny";

import { ENGINE_URL } from "../api/engine";
import { avcDescription, lengthPrefixed } from "./fmp4";
import { safeGetItem, safeSetItem } from "./safeStorage";
import { withDecoderStart } from "./videoDecoderGuard";

export interface ReplayFrame {
  kind: 1 | 4;
  tUs: number;
  key: boolean;
  /** Kind 1: an access unit (Annex-B). Kind 4: one Opus packet, without the index it came with. */
  data: Uint8Array;
}

export interface Replay {
  videoHeader: Uint8Array;
  audio: { channels: number; rate: number } | null;
  frames: ReplayFrame[];
}

const MAGIC = "PSRP1";

/** The windows a player can choose, in seconds (0: off). */
export const REPLAY_WINDOWS = [0, 15, 30, 60] as const;
export type ReplayWindow = (typeof REPLAY_WINDOWS)[number];
export const REPLAY_KEY = "ps4upload.rp.replay.v1";

export function loadReplayWindow(): ReplayWindow {
  const n = Number(safeGetItem(REPLAY_KEY));
  return (REPLAY_WINDOWS as readonly number[]).includes(n) ? (n as ReplayWindow) : 0;
}

export function saveReplayWindow(s: ReplayWindow): void {
  safeSetItem(REPLAY_KEY, String(s));
}

/** Audio frames in the PS4's order, one of each. A frame is `[u16 index][Opus]`; copies recovered
 *  from a later packet arrive late or twice, and the index (wrapping at 65536) says where they
 *  belong. The times stay the arrival times, in order: a decoder wants them rising. */
export function orderAudio(records: Array<{ tUs: number; data: Uint8Array }>): ReplayFrame[] {
  const seen = new Set<number>();
  const ordered: Array<{ seq: number; tUs: number; data: Uint8Array }> = [];
  let last = -1;
  for (const r of records) {
    if (r.data.length < 3) continue;
    const index = (r.data[0] << 8) | r.data[1];
    // Nearest to the last one, whichever way round: an index's high byte turns over every 2.56 s.
    let seq = index;
    if (last >= 0) {
      seq = last + ((index - last + 0x8000 + 0x10000 * 2) % 0x10000) - 0x8000;
    }
    last = Math.max(last, seq);
    if (seen.has(seq)) continue;
    seen.add(seq);
    ordered.push({ seq, tUs: r.tUs, data: r.data.subarray(2) });
  }
  const times = ordered.map((f) => f.tUs).sort((a, b) => a - b);
  return ordered
    .sort((a, b) => a.seq - b.seq)
    .map((f, i) => ({ kind: 4, tUs: times[i], key: false, data: f.data }));
}

/** Reads the engine's snapshot (rp_replay.rs `encode`). Throws on anything else. */
export function parseReplay(buf: ArrayBuffer): Replay {
  const b = new Uint8Array(buf);
  const dv = new DataView(buf);
  if (new TextDecoder().decode(b.subarray(0, 5)) !== MAGIC) throw new Error("not a replay");
  let i = 5;
  let videoHeader: Uint8Array | null = null;
  let audio: Replay["audio"] = null;
  const frames: ReplayFrame[] = [];
  const sound: Array<{ tUs: number; data: Uint8Array }> = [];
  while (i < b.length) {
    if (i + 13 > b.length) throw new Error("replay cut short");
    const kind = b[i];
    // t_us is a u64; a session's microseconds stay far below 2^53.
    const tUs = dv.getUint32(i + 1) * 2 ** 32 + dv.getUint32(i + 5);
    const len = dv.getUint32(i + 9);
    i += 13;
    let key = false;
    if (kind === 1) key = b[i++] === 1;
    if (i + len > b.length) throw new Error("replay cut short");
    const data = b.subarray(i, i + len);
    i += len;
    if (kind === 0) videoHeader = data;
    else if (kind === 3 && data.length >= 6) audio = { channels: data[0], rate: new DataView(data.buffer, data.byteOffset).getUint32(2) };
    else if (kind === 1) frames.push({ kind, tUs, key, data });
    else if (kind === 4) sound.push({ tUs, data });
  }
  if (!videoHeader) throw new Error("replay has no video header");
  frames.push(...orderAudio(sound));
  return { videoHeader, audio, frames };
}

const hex2 = (n: number) => n.toString(16).padStart(2, "0");

/** The H.264 codec string from the parameter sets (`avc1.PPCCLL` from the SPS), or "". */
export function avcCodecFromHeader(h: Uint8Array): string {
  for (let i = 0; i + 6 < h.length; i++) {
    if (h[i] === 0 && h[i + 1] === 0 && h[i + 2] === 1 && (h[i + 3] & 0x1f) === 7) {
      return `avc1.${hex2(h[i + 4])}${hex2(h[i + 5])}${hex2(h[i + 6])}`;
    }
  }
  return "";
}

function joined(a: Uint8Array, b: Uint8Array): Uint8Array {
  const out = new Uint8Array(a.length + b.length);
  out.set(a, 0);
  out.set(b, a.length);
  return out;
}

/** The picture's size, from decoding the first keyframe (exact whatever the stream's shape). */
async function probeSize(codec: string, header: Uint8Array, keyframe: Uint8Array): Promise<{ width: number; height: number }> {
  // H.264 as the stream's own decoder takes it (WebKit refuses Annex B with no description).
  const description = avcDescription(header);
  const data = description ? lengthPrefixed(keyframe, false, true) : keyframe;
  // The Linux app: the GL display WebKitGTK needs before a decoder (videoDecoderGuard).
  return withDecoderStart(() => probeSizeNow(codec, data, description));
}

async function probeSizeNow(
  codec: string,
  keyframe: Uint8Array,
  description: Uint8Array | null,
): Promise<{ width: number; height: number }> {
  let size: { width: number; height: number } | null = null;
  let failed: unknown = null;
  const dec = new VideoDecoder({
    output: (f) => {
      size ??= { width: f.displayWidth, height: f.displayHeight };
      f.close();
    },
    error: (e) => {
      failed = e;
    },
  });
  dec.configure({ codec, optimizeForLatency: true, ...(description ? { description } : {}) });
  dec.decode(new EncodedVideoChunk({ type: "key", timestamp: 0, data: keyframe }));
  await dec.flush().catch((e) => {
    failed ??= e;
  });
  if (dec.state !== "closed") dec.close();
  if (!size) throw failed instanceof Error ? failed : new Error("could not read the replay's picture size");
  return size;
}

async function decodeOpus(frames: ReplayFrame[], channels: number, rate: number, t0: number): Promise<AudioData[]> {
  const out: AudioData[] = [];
  let failed: unknown = null;
  const dec = new AudioDecoder({
    output: (d) => out.push(d),
    error: (e) => {
      failed = e;
    },
  });
  try {
    dec.configure({ codec: "opus", sampleRate: rate, numberOfChannels: channels });
    for (const f of frames) dec.decode(new EncodedAudioChunk({ type: "key", timestamp: f.tUs - t0, data: f.data }));
    await dec.flush();
    if (failed) throw failed;
    return out;
  } catch (e) {
    for (const d of out) d.close();
    throw failed ?? e;
  } finally {
    if (dec.state !== "closed") dec.close();
  }
}

/** The replay as an MP4 file. */
export async function replayToMp4(r: Replay): Promise<Blob> {
  const made: { output: Output | null } = { output: null };
  try {
    return await writeMp4(r, made);
  } catch (e) {
    await made.output?.cancel().catch(() => {});
    throw e;
  }
}

async function writeMp4(r: Replay, made: { output: Output | null }): Promise<Blob> {
  const video = r.frames.filter((f) => f.kind === 1);
  const first = video.findIndex((f) => f.key);
  if (first < 0) throw new Error("no keyframe in the replay yet");
  const t0 = video[first].tUs;
  const frames = video.slice(first);
  const audioFrames = r.frames.filter((f) => f.kind === 4 && f.tUs >= t0);

  const target = new BufferTarget();
  const output = new Output({ format: new Mp4OutputFormat({ fastStart: "in-memory" }), target });
  made.output = output;
  const vsrc = new EncodedVideoPacketSource("avc");
  output.addVideoTrack(vsrc, { frameRate: 60 });

  const a = r.audio;
  const aac = !!a && audioFrames.length > 0 && (await canEncodeAudio("aac", { numberOfChannels: a.channels, sampleRate: a.rate }));
  const aacSrc = aac ? new AudioSampleSource({ codec: "aac", bitrate: 160_000 }) : null;
  const opusSrc = !aac && a && audioFrames.length ? new EncodedAudioPacketSource("opus") : null;
  if (aacSrc) output.addAudioTrack(aacSrc);
  if (opusSrc) output.addAudioTrack(opusSrc);

  const codec = avcCodecFromHeader(r.videoHeader);
  if (!codec) throw new Error("the replay's video codec is not known");
  const firstKey = joined(r.videoHeader, frames[0].data);
  const { width, height } = await probeSize(codec, r.videoHeader, firstKey);

  await output.start();
  for (let i = 0; i < frames.length; i++) {
    const f = frames[i];
    const next = frames[i + 1]?.tUs ?? f.tUs + 16_667;
    await vsrc.add(
      new EncodedPacket(i === 0 ? firstKey : f.data, f.key ? "key" : "delta", (f.tUs - t0) / 1e6, Math.max(1, next - f.tUs) / 1e6),
      i === 0 ? { decoderConfig: { codec, codedWidth: width, codedHeight: height } } : undefined,
    );
  }
  if (aacSrc && a) {
    const decoded = await decodeOpus(audioFrames, a.channels, a.rate, t0);
    try {
      for (const d of decoded) {
        const s = new AudioSample(d);
        try {
          await aacSrc.add(s);
        } finally {
          s.close();
        }
      }
    } finally {
      for (const d of decoded) d.close();
    }
  } else if (opusSrc && a) {
    for (let i = 0; i < audioFrames.length; i++) {
      const f = audioFrames[i];
      const next = audioFrames[i + 1]?.tUs ?? f.tUs + 10_000;
      await opusSrc.add(
        new EncodedPacket(f.data, "key", (f.tUs - t0) / 1e6, Math.max(1, next - f.tUs) / 1e6),
        i === 0 ? { decoderConfig: { codec: "opus", numberOfChannels: a.channels, sampleRate: a.rate } } : undefined,
      );
    }
  }
  await output.finalize();
  if (!target.buffer) throw new Error("the MP4 came out empty");
  return new Blob([target.buffer], { type: "video/mp4" });
}

/** The engine's replay of the running stream with this PS4, as an MP4. */
export async function fetchReplayMp4(addr: string, baseUrl: string = ENGINE_URL): Promise<Blob> {
  const res = await fetch(`${baseUrl}/api/ps4/rp/replay?index=1&addr=${encodeURIComponent(addr)}`);
  if (!res.ok) {
    const body = (await res.json().catch(() => ({}))) as { error?: string; reason?: string };
    throw new Error(body.error || body.reason || `HTTP ${res.status}`);
  }
  return replayToMp4(parseReplay(await res.arrayBuffer()));
}
