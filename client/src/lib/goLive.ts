// Go live: the Remote Play picture straight to YouTube, Twitch, Kick, Facebook or a custom
// RTMP(S)/SRT server, run by the engine (engine rp_golive.rs, API.md "Go live and the live feed"),
// and the live feed for OBS (rp_live.rs). The types and the pure logic the screen uses; the calls
// are api/goLive.ts and the screen screens/GoLive.tsx. Not tried on a PS4 yet.

export type PresetId = "youtube" | "twitch" | "kick" | "facebook" | "custom";

export const PRESET_IDS: readonly PresetId[] = ["youtube", "twitch", "kick", "facebook", "custom"];

/** A limit check of the session against a site (engine golive_dest.rs `Check`). */
export interface LiveCheck {
  code: "codec" | "hdr" | "bitrate" | "height" | "fps";
  blocking: boolean;
  have: number | string;
  limit: number | string | string[];
  message: string;
}

export interface LivePreset {
  id: PresetId;
  name: string;
  server: string | null;
  needs_server: boolean;
  codecs: string[];
  max_kbps: number;
  max_height: number;
  max_fps: number;
  key_page: string;
  bandwidth_test: boolean;
  checks: LiveCheck[];
}

export interface LiveDestination {
  id: string;
  preset: PresetId;
  label: string;
  server: string;
  bandwidth_test: boolean;
  enabled: boolean;
  /** "…abcd": the key's last four characters (the key itself never leaves the engine). */
  key_hint: string;
  /** The saved key can't be read any more: the site must be added again. */
  key_lost?: boolean;
  name: string;
  checks?: LiveCheck[];
}

export interface LiveSession {
  host: string;
  codec: string;
  width: number;
  height: number;
  fps: number;
  bitrate_kbps: number;
}

export interface LiveProblem {
  code: string;
  message: string;
}

/** `stopping`: Stop was pressed and ffmpeg is finishing (a few seconds at most). */
export type LivePhase = "starting" | "live" | "reconnecting" | "waiting_for_play" | "stopping" | "ended" | "failed";

export interface LiveDestStatus {
  id: string;
  label: string;
  preset: PresetId;
  name: string;
  state: "connecting" | "live" | "retrying" | "failed";
  error: LiveProblem | null;
  bandwidth_test: boolean;
}

export interface LiveRun {
  phase: LivePhase;
  error: LiveProblem | null;
  started_s: number;
  live_s: number | null;
  reconnects: number;
  retry_in_s: number | null;
  kbps: number;
  fps: number;
  upload_skips: number;
  slow_upload: boolean;
  audio_kbps: number;
  destinations: LiveDestStatus[];
}

export interface FfmpegStatus {
  installed: boolean;
  version: string;
  supported: boolean;
  /** A download exists for this OS and CPU, but it can't run here (a Docker image). */
  needs_own?: boolean;
  download_bytes: number | null;
  install: {
    running: boolean;
    step: "downloading" | "verifying" | "unpacking" | null;
    done_bytes: number;
    total_bytes: number;
    error: string | null;
    message: string | null;
  };
}

export interface StreamStatus {
  ffmpeg: FfmpegStatus;
  /** "none": a phone, which can't go live yet. */
  pipeline?: "ffmpeg" | "native" | "none";
  session: LiveSession | null;
  presets: LivePreset[];
  destinations: LiveDestination[];
  store_error: string | null;
  live: LiveRun | null;
}

/** What the Add form holds. */
export interface DestinationDraft {
  preset: PresetId;
  key: string;
  /** Kick: the server URL; Custom: the full URL. */
  server: string;
  label: string;
  bandwidth_test: boolean;
}

export function emptyDraft(preset: PresetId): DestinationDraft {
  return { preset, key: "", server: "", label: "", bandwidth_test: preset === "twitch" };
}

/** The body the engine takes for an add (`POST /api/stream/destinations`). */
export function draftBody(d: DestinationDraft): Record<string, unknown> {
  const b: Record<string, unknown> = { preset: d.preset, key: d.key.trim() };
  if (d.label.trim()) b.label = d.label.trim();
  if (d.preset === "custom") b.url = d.server.trim();
  else if (d.preset === "kick") b.server = d.server.trim();
  if (d.preset === "twitch") b.bandwidth_test = d.bandwidth_test;
  return b;
}

/** Why the Add form can't be saved yet (the engine's own rules), or null. */
export type DraftProblem = "key_missing" | "key_invalid" | "server_missing" | "url_invalid";

const BAD_CHARS = /[\s|[\]\\'"]/;

export function draftProblem(d: DestinationDraft): DraftProblem | null {
  const key = d.key.trim();
  const server = d.server.trim();
  if (d.preset === "custom") {
    if (!/^(rtmps?|srt):\/\/[^/?\s]+/i.test(server) || BAD_CHARS.test(server)) return "url_invalid";
    if (key && (key.length < 4 || BAD_CHARS.test(key) || key.includes("://"))) return "key_invalid";
    return null;
  }
  if (d.preset === "kick") {
    if (!server) return "server_missing";
    if (!/^rtmps:\/\/[^/?\s]+/i.test(server) || BAD_CHARS.test(server)) return "url_invalid";
  }
  if (key.length < 4) return "key_missing";
  if (BAD_CHARS.test(key) || key.includes("://") || key.length > 512) return "key_invalid";
  return null;
}

/** h:mm:ss (or m:ss under an hour) for the LIVE chip. */
export function formatElapsed(s: number): string {
  const t = Math.max(0, Math.floor(s));
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const sec = String(t % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** "6.1 Mbps" / "850 kbps". */
export function formatKbps(kbps: number): string {
  if (!Number.isFinite(kbps) || kbps <= 0) return "0 kbps";
  return kbps >= 1000 ? `${(kbps / 1000).toFixed(1)} Mbps` : `${Math.round(kbps)} kbps`;
}

/** "6.1 Mbps · 60 fps" (units as the streaming sites write them). */
export function formatRate(kbps: number, fps: number): string {
  return `${formatKbps(kbps)} · ${Math.round(fps)} fps`;
}

/** A run that still goes (or tries to). */
export function isLive(run: LiveRun | null | undefined): boolean {
  return !!run && run.phase !== "ended" && run.phase !== "failed";
}

/** Roughly how much upload Go live needs: the video's bitrate, the sound, plus a margin. */
export function uploadNeededKbps(session: LiveSession | null, destinations: number, audioKbps = 160): number {
  if (!session) return 0;
  return Math.round((session.bitrate_kbps + audioKbps) * 1.2 * Math.max(1, destinations));
}

/** Where OBS (Media Source, input format mpegts) on the engine's computer reads the stream. */
export function liveFeedUrl(engineUrl: string): string {
  return `${engineUrl.replace(/\/+$/, "")}/api/ps4/rp/live.ts`;
}

/** The site's name: the four sites by their own names, a custom server in the user's language. */
export function presetLabel(id: PresetId, custom: string): string {
  return id === "custom" ? custom : ({ youtube: "YouTube", twitch: "Twitch", kick: "Kick", facebook: "Facebook" } as const)[id];
}

/** The i18n key for an engine code (a refusal's `reason`, or a run's or a site's `error.code`),
 *  or null when the engine's own sentence is all there is. Keys with `{site}` take the site's name. */
export const GOLIVE_CODE_KEYS: Readonly<Record<string, string>> = {
  unreachable: "golive_err_unreachable",
  tls: "golive_err_tls",
  rejected: "golive_err_rejected",
  codec_not_allowed: "golive_err_codec",
  dropped: "golive_err_dropped",
  stopped: "golive_err_stopped",
  all_failed: "golive_err_all_failed",
  ffmpeg_failed: "golive_err_ffmpeg_failed",
  audio_unavailable: "golive_err_audio_unavailable",
  srt_unsupported: "golive_err_srt_unsupported",
  destination_missing: "golive_err_destination_missing",
  not_found: "golive_err_destination_missing",
  preset_unknown: "golive_err_preset_unknown",
  key_lost: "golive_err_key_lost",
  key_missing: "golive_err_key_missing",
  key_invalid: "golive_err_key_invalid",
  server_missing: "golive_err_server_missing",
  url_invalid: "golive_err_url",
  store: "golive_err_store",
  disk: "golive_err_disk",
  unsupported: "golive_ffmpeg_unsupported",
  unpack: "golive_err_unpack",
  checksum: "golive_err_checksum",
  download: "golive_err_download",
  play_ended: "golive_err_play_ended",
  no_session: "golive_err_no_session",
  ffmpeg_missing: "golive_err_ffmpeg_missing",
  no_destinations: "golive_err_no_destinations",
  already_live: "golive_err_already_live",
};

/** The download's progress, 0-100. */
export function installPercent(f: FfmpegStatus): number {
  const { done_bytes, total_bytes } = f.install;
  if (!total_bytes) return 0;
  return Math.max(0, Math.min(100, Math.round((done_bytes / total_bytes) * 100)));
}
