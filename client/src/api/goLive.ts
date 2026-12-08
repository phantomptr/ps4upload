/**
 * Go live routes of the engine (API.md, "Go live and the live feed"): the status, starting and
 * stopping a run, the saved destinations (keys go in, only their last four characters come back),
 * and the ffmpeg download. Refusals come back as EngineError with the engine's `reason`
 * (lib/errorText.ts `goLiveErrorText` words them). Not tried on a PS4 yet.
 */
import { request, type RequestOptions } from "./engine";
import {
  draftBody,
  type DestinationDraft,
  type FfmpegStatus,
  type LiveDestination,
  type LiveRun,
  type StreamStatus,
} from "../lib/goLive";

const q = encodeURIComponent;
/** Starting a run waits for a stop still finishing (up to 10 s). */
const START_TIMEOUT_MS = 20_000;

export function goLiveStatus(opts?: RequestOptions): Promise<StreamStatus> {
  return request<StreamStatus>("/api/stream/status", opts);
}

export function goLiveStart(ids: string[], audioKbps = 160, opts?: RequestOptions): Promise<{ ok: boolean; live: LiveRun }> {
  return request("/api/stream/start", {
    method: "POST",
    json: { destinations: ids.map((key_id) => ({ key_id })), audio_kbps: audioKbps },
    timeoutMs: START_TIMEOUT_MS,
    ...opts,
  });
}

export function goLiveStop(opts?: RequestOptions): Promise<{ ok: boolean }> {
  return request("/api/stream/stop", { method: "POST", json: {}, ...opts });
}

export function goLiveAdd(d: DestinationDraft, opts?: RequestOptions): Promise<LiveDestination> {
  return request("/api/stream/destinations", { method: "POST", json: draftBody(d), ...opts });
}

/** Change a saved destination: only what is sent changes (no key keeps the saved one). */
export function goLiveUpdate(
  id: string,
  patch: { enabled?: boolean; bandwidth_test?: boolean; label?: string },
  opts?: RequestOptions,
): Promise<LiveDestination> {
  return request(`/api/stream/destinations/${q(id)}`, { method: "POST", json: patch, ...opts });
}

export function goLiveRemove(id: string, opts?: RequestOptions): Promise<{ ok: boolean }> {
  return request(`/api/stream/destinations/${q(id)}`, { method: "DELETE", ...opts });
}

/** Start the ffmpeg download; its progress is in the status. */
export function goLiveInstallFfmpeg(opts?: RequestOptions): Promise<{ ok: boolean; ffmpeg: FfmpegStatus }> {
  return request("/api/stream/tools/ffmpeg/install", { method: "POST", json: {}, ...opts });
}
