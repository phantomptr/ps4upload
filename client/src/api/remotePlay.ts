/**
 * Remote Play routes of the engine (API.md, "Remote Play"): pairing with the PIN the PS4 shows,
 * the saved pairing, wake, start and stop. The picture, sound and pad go over the WebSocket at
 * `remotePlayWsUrl` (lib/rpStream.ts). Not tried on a PS4 yet.
 */
import { ENGINE_URL, EngineError, request, type RequestOptions } from "./engine";

const q = encodeURIComponent;

/** Pairing waits for the PS4 (a search, then retries): longer than a usual call. */
const REGIST_TIMEOUT_MS = 60_000;
/** A wake is one message, but the name lookup may take a moment. */
const WAKE_TIMEOUT_MS = 15_000;

export type RpSession = "idle" | "starting" | "streaming" | "ending";

export interface RpStatus {
  registered: boolean;
  nickname: string | null;
  session: RpSession;
  /** Why the last session ended, when it did not end on our stop. */
  error: string | null;
}

export interface RpRegistered {
  nickname: string;
  mac: string;
}

export interface RpStarted {
  width: number;
  height: number;
  fps: number;
}

/** A start: 720p at 30 fps by default; 1080p is for a PS4 Pro. */
export interface RpQuality {
  height: 720 | 1080;
  fps: 30 | 60;
}

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}

function sessionOf(v: unknown): RpSession {
  return v === "starting" || v === "streaming" || v === "ending" ? v : "idle";
}

function strOrNull(v: unknown): string | null {
  return typeof v === "string" && v ? v : null;
}

export async function rpStatus(addr: string, opts?: RequestOptions): Promise<RpStatus> {
  const j = obj(await request(`/api/ps4/rp/status?addr=${q(addr)}`, opts));
  return {
    registered: j.registered === true,
    nickname: strOrNull(j.nickname),
    session: sessionOf(j.session),
    error: strOrNull(j.error),
  };
}

/** Pair with the 8-digit PIN from the PS4's Add Device screen. The engine reads the PSN account id
 *  from the PS4 through the helper. */
export async function rpRegister(addr: string, pin: string, opts?: RequestOptions): Promise<RpRegistered> {
  const j = obj(
    await request("/api/ps4/rp/regist", {
      method: "POST",
      json: { addr, pin },
      timeoutMs: REGIST_TIMEOUT_MS,
      ...opts,
    }),
  );
  return { nickname: strOrNull(j.nickname) ?? "", mac: strOrNull(j.mac) ?? "" };
}

/** Remove the saved pairing; true when there was one. */
export async function rpForget(addr: string, opts?: RequestOptions): Promise<boolean> {
  const j = obj(await request("/api/ps4/rp/forget", { method: "POST", json: { addr }, ...opts }));
  return j.forgotten === true;
}

export async function rpWake(addr: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/rp/wake", { method: "POST", json: { addr }, timeoutMs: WAKE_TIMEOUT_MS, ...opts });
}

export async function rpStart(addr: string, quality: RpQuality, opts?: RequestOptions): Promise<RpStarted> {
  const j = obj(
    await request("/api/ps4/rp/start", {
      method: "POST",
      json: { addr, height: quality.height, fps: quality.fps },
      ...opts,
    }),
  );
  const n = (v: unknown, d: number) => (typeof v === "number" && Number.isFinite(v) ? v : d);
  return { width: n(j.width, quality.height === 1080 ? 1920 : 1280), height: n(j.height, quality.height), fps: n(j.fps, quality.fps) };
}

/** Stop the session; true when one was running. */
export async function rpStop(addr: string, opts?: RequestOptions): Promise<boolean> {
  const j = obj(await request("/api/ps4/rp/stop", { method: "POST", json: { addr }, ...opts }));
  return j.stopped === true;
}

/** The WebSocket that carries the session's picture, sound and pad. */
export function remotePlayWsUrl(addr: string, baseUrl: string = ENGINE_URL): string {
  return `${baseUrl.replace(/^http/, "ws")}/api/ps4/rp/ws?addr=${q(addr)}`;
}

/** The screen's own words for a Remote Play refusal, or null for the usual engine wording. */
export function rpErrorKey(err: unknown): string | null {
  const reason = err instanceof EngineError ? err.reason : undefined;
  switch (reason) {
    case "wrong_pin":
      return "rp_err_wrong_pin";
    case "not_answering":
      return "rp_err_not_answering";
    case "no_account":
      return "rp_err_no_account";
    case "not_registered":
      return "rp_err_not_registered";
    case "busy":
      return "rp_err_busy";
    default:
      return null;
  }
}
