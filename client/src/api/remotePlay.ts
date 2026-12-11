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
  /** The same as a word (`passcode_cancelled`, `busy`, `asleep`, …), for the app's own text. */
  code: string | null;
  /** The PS4 waits for the user's sign-in passcode. */
  passcode: boolean;
}

/** One pairing try (`GET /api/ps4/rp/pair/attempts`). Never a PIN or a key. */
export interface RpPairAttempt {
  atMs: number;
  addr: string;
  ok: boolean;
  /** The PS4's refusal code, such as 80108b09. */
  code: string | null;
  /** not_answering, wrong_pin, no_account, refused. */
  reason: string | null;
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
    code: strOrNull(j.code),
    passcode: j.passcode === true,
  };
}

/** The last pairing tries since the engine started, oldest first. */
export async function rpPairAttempts(opts?: RequestOptions): Promise<RpPairAttempt[]> {
  const j = obj(await request("/api/ps4/rp/pair/attempts", opts));
  const list = Array.isArray(j.attempts) ? j.attempts : [];
  return list.map((a) => {
    const o = obj(a);
    return {
      atMs: typeof o.at_ms === "number" ? o.at_ms : 0,
      addr: strOrNull(o.addr) ?? "",
      ok: o.ok === true,
      code: strOrNull(o.code),
      reason: strOrNull(o.reason),
    };
  });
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

/** Wake & sign in waits for the PS4 to boot, and for the passcode while the user types it. */
const WAKE_LOGIN_TIMEOUT_MS = 200_000;

/** A Wake & sign in step: done (`signedIn`), or the PS4 asks for the user's passcode (`id`). */
export type WakeLoginStep =
  | { kind: "done"; signedIn: boolean; passcodeNeeded: boolean }
  | { kind: "passcode"; id: string; retry: boolean; waitS: number };

function wakeLoginStep(j: Record<string, unknown>): WakeLoginStep {
  if (j.state === "passcode" && typeof j.id === "string") {
    return { kind: "passcode", id: j.id, retry: j.retry === true, waitS: typeof j.wait_s === "number" ? j.wait_s : 180 };
  }
  return { kind: "done", signedIn: j.signed_in === true, passcodeNeeded: j.passcode_needed === true };
}

/** Wake the PS4 and sign its paired user in, without a stream. Not tried on a PS4 yet. */
export async function wakeLogin(addr: string, opts?: RequestOptions): Promise<WakeLoginStep> {
  return wakeLoginStep(
    obj(
      await request("/api/ps4/power/wake-login", {
        method: "POST",
        json: { addr, ask_passcode: true },
        timeoutMs: WAKE_LOGIN_TIMEOUT_MS,
        ...opts,
      }),
    ),
  );
}

/** The user's passcode (or cancel) for a held Wake & sign in. */
export async function wakeLoginPasscode(
  id: string,
  answer: { passcode: string } | { cancel: true },
  opts?: RequestOptions,
): Promise<WakeLoginStep> {
  return wakeLoginStep(
    obj(
      await request("/api/ps4/power/wake-login/passcode", {
        method: "POST",
        json: { id, ...answer },
        timeoutMs: WAKE_LOGIN_TIMEOUT_MS,
        ...opts,
      }),
    ),
  );
}

/** Start a session, set up for typing into the PS4's on-screen keyboard. */
export async function rpStart(
  addr: string,
  quality: RpQuality,
  opts?: RequestOptions & { mic?: boolean; replayS?: number; keepAliveS?: number; bitrateKbps?: number; lowLatency?: boolean },
): Promise<RpStarted> {
  const j = obj(
    await request("/api/ps4/rp/start", {
      method: "POST",
      json: { addr, height: quality.height, fps: quality.fps, keyboard: true, ...(opts?.mic ? { mic: true } : {}), ...(opts?.replayS ? { replay_s: opts.replayS } : {}), ...(opts?.keepAliveS ? { keep_alive_s: opts.keepAliveS } : {}), ...(opts?.bitrateKbps ? { bitrate_kbps: opts.bitrateKbps } : {}), ...(opts?.lowLatency ? { low_latency: true } : {}) },
      ...opts,
    }),
  );
  const n = (v: unknown, d: number) => (typeof v === "number" && Number.isFinite(v) ? v : d);
  return { width: n(j.width, quality.height === 1080 ? 1920 : 1280), height: n(j.height, quality.height), fps: n(j.fps, quality.fps) };
}

/** Stop the session; true when one was running. While friends play through a Play Room the engine
 *  refuses (409 `friends_playing`, see `isFriendsPlaying`) until the person has said yes:
 *  `confirmFriends` says they have. */
export async function rpStop(addr: string, opts?: RequestOptions & { confirmFriends?: boolean }): Promise<boolean> {
  const { confirmFriends, ...rest } = opts ?? {};
  const j = obj(
    await request("/api/ps4/rp/stop", { method: "POST", json: confirmFriends ? { addr, confirm_friends: true } : { addr }, ownFriendsAsk: true, ...rest }),
  );
  return j.stopped === true;
}

/** The engine's "friends playing" refusal (together_guard.rs): the request would end the game of
 *  friends who are in through a Play Room, and goes through once sent again with the person's yes. */
export function isFriendsPlaying(e: unknown): boolean {
  return e instanceof EngineError && e.status === 409 && (e.code === "friends_playing" || e.message === "friends_playing");
}

/** The WebSocket that carries the session's picture, sound and pad. */
export function remotePlayWsUrl(addr: string, baseUrl: string = ENGINE_URL): string {
  return `${baseUrl.replace(/^http/, "ws")}/api/ps4/rp/ws?addr=${q(addr)}`;
}
