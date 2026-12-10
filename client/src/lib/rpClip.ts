// Recording a clip of Play's stream on this computer: the picture (the canvas) and the sound go
// into the browser's MediaRecorder, and the clip is saved as a file when the recording stops.
// Nothing is sent anywhere. Pure parts are tested without a stream.

/** MediaRecorder formats, best first: MP4 (H.264 + AAC) plays everywhere a clip is shared; WebM
 *  is what Chromium on Linux and older Chromium record. */
const RECORDER_TYPES: Array<{ mime: string; ext: string }> = [
  { mime: "video/mp4;codecs=avc1,mp4a.40.2", ext: "mp4" },
  { mime: "video/mp4;codecs=avc1", ext: "mp4" },
  { mime: "video/mp4", ext: "mp4" },
  { mime: "video/webm;codecs=vp9,opus", ext: "webm" },
  { mime: "video/webm;codecs=vp8,opus", ext: "webm" },
  { mime: "video/webm", ext: "webm" },
];

/** The first recording format this device records, or null (`supported` is
 *  MediaRecorder.isTypeSupported). */
export function recorderType(supported: (mime: string) => boolean): { mime: string; ext: string } | null {
  for (const t of RECORDER_TYPES) {
    try {
      if (supported(t.mime)) return t;
    } catch {
      // A check that throws is not a yes.
    }
  }
  return null;
}

/** True when this device can record a clip of a canvas. */
export function canRecordClips(): boolean {
  if (typeof MediaRecorder === "undefined" || typeof HTMLCanvasElement === "undefined") return false;
  if (typeof (HTMLCanvasElement.prototype as { captureStream?: unknown }).captureStream !== "function") return false;
  return recorderType((m) => MediaRecorder.isTypeSupported(m)) !== null;
}

/** How long a clip runs before it is stopped and saved on its own: it is held in memory until
 *  then (about 60 MB a minute). */
export const MAX_CLIP_MS = 10 * 60_000;

/** `m:ss` (or `h:mm:ss`) for a recording's running time. */
export function clipClock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** The clip's file name: when it started, in the same form as a saved picture. */
export function clipName(at: Date, ext: string): string {
  const stamp = at.toISOString().replace(/[:.]/g, "-").slice(0, 19);
  return `ps4-remote-play-${stamp}.${ext}`;
}

/** What the stream gives a recording: its picture and sound, and how to let them go after. */
export interface ClipSource {
  stream: MediaStream;
  release: () => void;
}

/** One recording: started at once, `stop()` gives the clip (null when nothing was recorded). */
export class ClipRecorder {
  private readonly recorder: MediaRecorder;
  private readonly parts: Blob[] = [];
  private readonly done: Promise<Blob | null>;
  readonly ext: string;
  readonly startedAt = new Date();

  constructor(private readonly source: ClipSource) {
    const type = recorderType((m) => MediaRecorder.isTypeSupported(m));
    if (!type) throw new Error("no recording format");
    this.ext = type.ext;
    this.recorder = new MediaRecorder(source.stream, { mimeType: type.mime, videoBitsPerSecond: 8_000_000 });
    this.recorder.ondataavailable = (e) => {
      if (e.data.size > 0) this.parts.push(e.data);
    };
    this.done = new Promise((resolve) => {
      this.recorder.onstop = () => {
        this.source.release();
        resolve(this.parts.length ? new Blob(this.parts, { type: type.mime.split(";")[0] }) : null);
      };
    });
    // A part each second, so a clip stopped by the stream's end keeps what was recorded.
    this.recorder.start(1000);
  }

  stop(): Promise<Blob | null> {
    if (this.recorder.state !== "inactive") this.recorder.stop();
    return this.done;
  }
}
