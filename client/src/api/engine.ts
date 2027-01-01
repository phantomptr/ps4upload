/**
 * The engine's HTTP API (the `ps4upload-engine` the desktop app starts on 127.0.0.1:19310).
 * Every call goes through `request`, which turns each way a call can fail into an `EngineError`
 * with a `kind` and `reason` the screens word for the user (lib/errorText.ts).
 */

import type { DataFolderProblem } from "../lib/dataFolder";
import { savedEngineUrl } from "../lib/engineUrl";

/** The engine's usual port. */
const ENGINE_PORT = 19310;

/** The port the desktop app's shell put its engine on: another one when something else has the
 *  usual port (src-tauri/src/engine.rs, `page_script`). */
export function localEnginePort(w: unknown): number {
  const n = (w as { __PS4U_ENGINE_PORT__?: unknown } | undefined)?.__PS4U_ENGINE_PORT__;
  return typeof n === "number" && Number.isInteger(n) && n > 0 && n < 65536 ? n : ENGINE_PORT;
}

/** The engine the desktop app starts on this computer. */
export const LOCAL_ENGINE_URL = `http://127.0.0.1:${localEnginePort(typeof window === "undefined" ? undefined : window)}`;

/**
 * Where the engine is. A page the engine serves itself (the web UI) carries
 * `<meta name="ps4upload-base" content="/prefix">`: that engine is the page's own address plus the
 * prefix, whichever computer the browser runs on. Anywhere else (the desktop app, the dev server,
 * tests) it is the local engine.
 */
export function engineUrlFor(
  doc: Pick<Document, "querySelector"> | undefined,
  origin: string | undefined,
  /** An engine elsewhere the desktop app was pointed at (Settings › App › Engine); "" for none. */
  chosen = "",
): string {
  const base = doc
    ?.querySelector('meta[name="ps4upload-base"]')
    ?.getAttribute("content");
  if (base === null || base === undefined || !origin) return chosen || LOCAL_ENGINE_URL;
  return origin + base.replace(/\/+$/, "");
}

export const ENGINE_URL = engineUrlFor(
  typeof document === "undefined" ? undefined : document,
  typeof window === "undefined" ? undefined : window.location.origin,
  savedEngineUrl(),
);

const DEFAULT_TIMEOUT_MS = 8000;
/** Starting a job on the PS4: the engine waits up to 10 s for one that was just there. */
const JOB_START_TIMEOUT_MS = 30_000;
/** The longest an answer that has begun may take to arrive. */
const BODY_TIMEOUT_MS = 60_000;

export type EngineErrorKind =
  "unreachable" | "timeout" | "http" | "bad_response";

/** The engine's `reason` tokens the app acts on (docs/API.md). */
export type EngineReason =
  | "helper_not_running"
  | "not_paired"
  | "unsupported"
  | "busy"
  | "bad_request"
  | "not_found"
  | "unreachable"
  | "refused"
  | "not_a_package"
  | "bad_name";

export class EngineError extends Error {
  readonly kind: EngineErrorKind;
  /** The HTTP status, for kind "http". */
  readonly status?: number;
  /** The engine's `reason` token, for kind "http" when it sent one. */
  readonly reason?: string;
  /** The PS4's own code (header `x-ps4-code`) when the PS4 said no (reason `refused`). */
  readonly code?: string;
  /** The package's title ID when an install was refused (the engine reads it from the package). */
  titleId?: string;
  /** The engine's `why` beside `not_paired`: what lets this device in (see {@link NotPairedWhy}). */
  why?: string;
  /** The engine's `power` beside `helper_not_running`: `standby` for a PS4 in rest mode. */
  power?: string;
  /** Who is playing, when the engine refused to end their game (409 `friends_playing`). */
  friends?: string[];
  /** What a helper send would cut off (409 `console_busy`): `upload`, `install`, `extract`, `saves`… */
  running?: string[];
  /** Seconds until a helper may be sent there again (429 `cooldown`). */
  retryAfterS?: number;
  constructor(
    kind: EngineErrorKind,
    message: string,
    status?: number,
    reason?: string,
    code?: string,
  ) {
    super(message);
    this.name = "EngineError";
    this.kind = kind;
    this.status = status;
    this.reason = reason;
    this.code = code;
  }
}

/** Told about every failed call (lib/appLog.ts keeps them for a bug report). */
type FailureListener = (method: string, path: string, err: EngineError) => void;
let failureListener: FailureListener | null = null;
export function onEngineFailure(fn: FailureListener | null): void {
  failureListener = fn;
}

type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;

export interface RequestOptions {
  method?: "GET" | "POST" | "PUT" | "DELETE";
  /** Sent as JSON. */
  json?: unknown;
  /** Sent as it is (a file's bytes), instead of `json`. */
  bytes?: Uint8Array<ArrayBuffer>;
  timeoutMs?: number;
  /** The caller asks by itself when the engine says friends are playing on that PS4. */
  ownFriendsAsk?: boolean;
  /** A background check: a failure is not kept for a bug report (it would repeat every poll). */
  quiet?: boolean;
  /** For tests. */
  fetchImpl?: FetchLike;
  baseUrl?: string;
}

/** A list of words in the engine's refusal: `friends` who are playing, what is `running`. */
function wordsIn(body: string, field: "friends" | "running"): string[] {
  try {
    const f = (JSON.parse(body) as Record<string, unknown>)[field];
    return Array.isArray(f) ? f.filter((x): x is string => typeof x === "string").slice(0, 8) : [];
  } catch {
    return [];
  }
}

/** A whole number in the engine's refusal, 0 when it has none. */
function numberIn(body: string, field: string): number {
  try {
    const n = (JSON.parse(body) as Record<string, unknown>)[field];
    return typeof n === "number" && n > 0 ? Math.ceil(n) : 0;
  } catch {
    return 0;
  }
}

/** The engine's own words for a failed call: `{ "error": "..." }`, `{ "message": "..." }`, or the
 *  plain text of the body, and its `reason` token when it sent one. */
function errorParts(body: string): {
  text: string;
  reason?: string;
  titleId?: string;
  code?: string;
  why?: string;
  power?: string;
} {
  const trimmed = body.trim();
  if (!trimmed) return { text: "" };
  try {
    const json: unknown = JSON.parse(trimmed);
    if (json && typeof json === "object") {
      const o = json as Record<string, unknown>;
      const reason =
        typeof o.reason === "string" && o.reason ? o.reason : undefined;
      const titleId =
        typeof o.title_id === "string" && o.title_id ? o.title_id : undefined;
      const code = typeof o.code === "string" && o.code ? o.code : undefined;
      const why = typeof o.why === "string" && o.why ? o.why : undefined;
      const power = typeof o.power === "string" ? o.power : undefined;
      for (const k of ["error", "message", "detail"]) {
        if (typeof o[k] === "string" && o[k])
          return { text: o[k] as string, reason, titleId, code, why, power };
      }
      return { text: "", reason, titleId, code, why, power };
    }
  } catch {
    // Not JSON: the text itself.
  }
  return { text: trimmed.slice(0, 300) };
}

export async function request<T = unknown>(
  path: string,
  opts: RequestOptions = {},
): Promise<T> {
  try {
    return await askingFirst<T>(path, opts);
  } catch (e) {
    if (e instanceof EngineError && failureListener && !opts.quiet) {
      try {
        failureListener(opts.method ?? "GET", path, e);
      } catch {
        // A listener's failure is never the call's.
      }
    }
    throw e;
  }
}

/** Asks the person whether to end friends' game (the app shell sets it). */
export type FriendsAsk = (friends: string[]) => Promise<boolean>;
let friendsAsk: FriendsAsk | null = null;
export function setFriendsAsk(ask: FriendsAsk | null): void {
  friendsAsk = ask;
}

/** A call the engine refuses while friends play on that PS4 (it would end their game) is made
 *  again after the person's yes. A background call is never asked about. */
async function askingFirst<T>(path: string, opts: RequestOptions): Promise<T> {
  try {
    return await requestOnce<T>(path, opts);
  } catch (e) {
    if (!(e instanceof EngineError) || !e.friends || opts.quiet || opts.ownFriendsAsk || !friendsAsk) throw e;
    if (!(await friendsAsk(e.friends))) throw e;
    return requestOnce<T>(`${path}${path.includes("?") ? "&" : "?"}confirm_friends=1`, opts);
  }
}

async function requestOnce<T>(path: string, opts: RequestOptions): Promise<T> {
  const fetchImpl: FetchLike =
    opts.fetchImpl ?? ((input, init) => fetch(input, init));
  const url = `${opts.baseUrl ?? ENGINE_URL}${path}`;
  const controller = new AbortController();
  let timedOut = false;
  const giveUpAfter = (ms: number) =>
    setTimeout(() => {
      timedOut = true;
      controller.abort();
    }, ms);
  const timeoutMs = opts.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  const timer = giveUpAfter(timeoutMs);
  let res: Response;
  try {
    const init: RequestInit = {
      method: opts.method ?? "GET",
      signal: controller.signal,
    };
    if (opts.json !== undefined) {
      init.headers = { "Content-Type": "application/json" };
      init.body = JSON.stringify(opts.json);
    } else if (opts.bytes !== undefined) {
      init.headers = { "Content-Type": "application/octet-stream" };
      init.body = opts.bytes;
    }
    res = await fetchImpl(url, init);
  } catch (e) {
    if (timedOut)
      throw new EngineError("timeout", `${path}: no answer in time`);
    throw new EngineError(
      "unreachable",
      `${path}: ${e instanceof Error ? e.message : String(e)}`,
    );
  } finally {
    clearTimeout(timer);
  }
  let body: string;
  // The rest of the answer can stay away too (a phone that lost its Wi-Fi after the start).
  const bodyTimer = giveUpAfter(Math.max(timeoutMs, BODY_TIMEOUT_MS));
  try {
    body = await res.text();
  } catch (e) {
    if (timedOut) throw new EngineError("timeout", `${path}: the answer stopped half-way`);
    throw new EngineError(
      "bad_response",
      `${path}: ${e instanceof Error ? e.message : String(e)}`,
    );
  } finally {
    clearTimeout(bodyTimer);
  }
  if (!res.ok) {
    const { text, reason, titleId, code: bodyCode, why, power } = errorParts(body);
    // The body's copy first: a page on another origin cannot always read the header.
    const code = bodyCode || res.headers?.get("x-ps4-code") || undefined;
    const err = new EngineError(
      "http",
      text || `HTTP ${res.status}`,
      res.status,
      reason,
      code,
    );
    if (titleId) err.titleId = titleId;
    if (why) err.why = why;
    if (power) err.power = power;
    if (res.status === 409 && code === "friends_playing") err.friends = wordsIn(body, "friends");
    if (res.status === 409 && reason === "console_busy") err.running = wordsIn(body, "running");
    if (res.status === 429) err.retryAfterS = numberIn(body, "retry_after_s");
    throw err;
  }
  if (!body.trim()) return {} as T;
  try {
    return JSON.parse(body) as T;
  } catch {
    throw new EngineError("bad_response", `${path}: the answer was not JSON`);
  }
}

/** The i18n key that says what went wrong, for a screen. */
export function engineErrorKey(err: unknown): string {
  if (err instanceof EngineError) {
    switch (err.reason) {
      case "helper_not_running":
        return "err_helper_not_running";
      case "not_paired":
        return "err_not_paired";
      case "unsupported":
        return "err_unsupported";
      case "busy":
        return "err_busy";
      case "not_found":
        return "err_not_found";
      case "unreachable":
        return "err_console_unreachable";
    }
    switch (err.kind) {
      case "unreachable":
        return "err_engine_unreachable";
      case "timeout":
        return "err_timeout";
      case "bad_response":
        return "err_bad_response";
      case "http":
        return "err_request_failed";
    }
  }
  return "err_request_failed";
}

function str(
  o: Record<string, unknown>,
  ...keys: string[]
): string | undefined {
  for (const k of keys) {
    const v = o[k];
    if (typeof v === "string" && v) return v;
    if (typeof v === "number") return String(v);
  }
  return undefined;
}

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : {};
}

export interface EngineVersion {
  version: string;
}

export async function getEngineVersion(
  opts?: RequestOptions,
): Promise<EngineVersion> {
  const json = obj(await request("/api/version", { timeoutMs: 3000, ...opts }));
  return { version: str(json, "version", "engine_version") ?? "" };
}

/** What keeps the engine from writing to its data folder; null when nothing does, or for an engine
 *  without the route. */
export async function getDataFolder(opts?: RequestOptions): Promise<DataFolderProblem | null> {
  let json: Record<string, unknown>;
  try {
    json = obj(await request("/api/data-folder", opts));
  } catch (e) {
    if (e instanceof EngineError && e.status === 404) return null;
    throw e;
  }
  const o = obj(json.problem);
  const dir = str(o, "dir");
  if (!dir) return null;
  return {
    dir,
    owner: str(o, "owner"),
    user: str(o, "user"),
    error: str(o, "error") ?? "",
    command: str(o, "command"),
    restart: o.restart === true,
    read_only: o.read_only === true,
  };
}

/** Why a helper that answers has not let this device in: `code`, the TV shows a code to type;
 *  `closed`, it takes no new device (a helper from 0.0.8 or older); `approval`, it waits for a
 *  device that already uses the PS4 to allow this one; `blocked`, someone blocked this one. */
export type NotPairedWhy = "code" | "closed" | "approval" | "blocked";

/** The engine's `why`, or the closest one for an engine that only words it: its sentence names a
 *  code when the TV shows one. */
function notPairedWhy(why: unknown, text = ""): NotPairedWhy {
  if (why === "code" || why === "closed" || why === "approval" || why === "blocked") return why;
  return /\bcode\b/i.test(text) ? "code" : "closed";
}

/** What runs on the PS4 that a restart of the helper would stop. */
export interface HelperBusy {
  uploads: number;
  install: boolean;
  extract: boolean;
  /** Save backups and restores (0 from a helper that does not count them). */
  saves: number;
  /** Nothing a restart would stop. */
  idle: boolean;
}

/** The status' `busy`, or undefined when there is none or it does not read. */
export function parseHelperBusy(v: unknown): HelperBusy | undefined {
  if (!v || typeof v !== "object" || Array.isArray(v)) return undefined;
  const o = v as Record<string, unknown>;
  const count = (k: string) => (typeof o[k] === "number" ? Math.max(0, o[k] as number) : 0);
  const uploads = count("uploads");
  const saves = count("saves");
  const on = (k: string) => o[k] === true || (typeof o[k] === "number" && (o[k] as number) > 0);
  const install = on("install");
  const extract = on("extract");
  return { uploads, install, extract, saves, idle: uploads === 0 && !install && !extract && saves === 0 };
}

export interface ConsoleStatus {
  /** The helper answered. */
  helperUp: boolean;
  firmware?: string;
  model?: string;
  helperVersion?: string;
  /** false: the helper runs but has not let this device in yet; `why` says what does. */
  paired?: boolean;
  why?: NotPairedWhy;
  /** What a restart of the helper would stop on the PS4; left out by a helper that can't say. */
  busy?: HelperBusy;
  /** The engine's text when the helper did not answer. */
  detail?: string;
  /** The PS4 is in rest mode. */
  resting?: boolean;
}

/** The PS4's helper state. A helper that isn't running (502 `helper_not_running`) is an answer,
 *  not a failure; anything else (the engine down, the PS4 not answering) throws. */
export async function getConsoleStatus(
  addr: string,
  opts?: RequestOptions,
): Promise<ConsoleStatus> {
  let json: Record<string, unknown>;
  try {
    json = obj(
      await request(`/api/ps4/status?addr=${encodeURIComponent(addr)}`, opts),
    );
  } catch (e) {
    if (e instanceof EngineError && e.reason === "helper_not_running") {
      return { helperUp: false, detail: e.message, ...(e.power === "standby" ? { resting: true } : {}) };
    }
    // It answers, it only hasn't let this device in (an older engine's way of saying it).
    if (e instanceof EngineError && e.reason === "not_paired") {
      return { helperUp: true, paired: false, why: notPairedWhy(e.why, e.message), detail: e.message };
    }
    throw e;
  }
  if (json.paired === false && json.helper_running !== false) {
    return {
      helperUp: true,
      paired: false,
      why: notPairedWhy(json.why, str(json, "error", "message")),
      firmware: str(json, "fw", "firmware", "fw_version"),
      model: str(json, "model"),
      helperVersion: str(json, "version", "helper_version"),
      detail: str(json, "error", "message"),
    };
  }
  const busy = parseHelperBusy(json.busy);
  const helperUp =
    typeof json.ok === "boolean"
      ? json.ok
      : typeof json.reachable === "boolean"
        ? json.reachable
        : typeof json.error !== "string";
  return {
    helperUp,
    firmware: str(json, "fw", "firmware", "fw_version"),
    model: str(json, "model"),
    helperVersion: str(json, "version", "helper_version"),
    paired: typeof json.paired === "boolean" ? json.paired : undefined,
    ...(busy ? { busy } : {}),
    detail: str(json, "error", "message"),
  };
}

/** Pair with a helper this engine didn't send, using the code the PS4 shows on the TV. */
export async function pairConsole(
  addr: string,
  code: string,
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/pair", {
    method: "POST",
    json: { addr, code },
    timeoutMs: 15000,
    ...opts,
  });
}

/** The PS4 at this address is the person's although its helper has a new key: the old one is forgotten. */
export async function acceptNewKey(addr: string): Promise<void> {
  await request("/api/ps4/pair/forget", { method: "POST", json: { addr }, timeoutMs: 15000 });
}

/** Turns the helper on this PS4 off (it stays off until it is sent again). */
/** Removes PS4Upload's own files from the PS4 (not its pairing keys; the sign-in backup only when
 *  `keepNpBackup` is false), then stops the helper. */
export async function removeHelperFromPs4(
  addr: string,
  keepNpBackup: boolean,
  opts?: RequestOptions,
): Promise<{ removed: number; failed: number }> {
  const json = obj(
    await request("/api/ps4/remove-helper", {
      method: "POST",
      json: { addr, keep_np_backup: keepNpBackup },
      timeoutMs: 600000,
      ...opts,
    }),
  );
  return {
    removed: Array.isArray(json.removed) ? json.removed.length : 0,
    failed: Array.isArray(json.failed) ? json.failed.length : 0,
  };
}

/** nexHEN on the PS4: its folder is there, it runs now, and it starts the helper at boot. */
export interface NexhenState {
  installed: boolean;
  running: boolean;
  autoload: boolean;
  /** The fan target nexHEN holds, in °C; left out when it holds none or the engine does not say. */
  fanTarget?: number;
}

export function parseNexhen(json: Record<string, unknown>): NexhenState {
  const fan = temp(json.fan_target);
  return {
    installed: json.installed === true,
    running: json.running === true,
    autoload: json.autoload === true,
    ...(fan !== null && fan > 0 ? { fanTarget: fan } : {}),
  };
}

export async function getNexhen(addr: string, opts?: RequestOptions): Promise<NexhenState> {
  return parseNexhen(obj(await request(`/api/ps4/nexhen?addr=${encodeURIComponent(addr)}`, opts)));
}

/** The helper as a download: `bin`, one file for any payload sender; `elf`, for a running ELF loader. */
export function helperFileUrl(kind: "bin" | "elf"): string {
  return `${ENGINE_URL}/api/payloads/helper-file?kind=${kind}`;
}

/** Whether the one-file helper is in the folder GoldHEN's LaunchPad lists. */
export async function getGoldhenHelper(addr: string, opts?: RequestOptions): Promise<boolean> {
  return obj(await request(`/api/ps4/goldhen/helper?addr=${encodeURIComponent(addr)}`, opts)).on === true;
}

/** Puts the one-file helper there (again: with this app's version). */
export async function putGoldhenHelper(addr: string): Promise<boolean> {
  return obj(await request("/api/ps4/goldhen/helper", { method: "POST", json: { addr }, timeoutMs: 120000 })).on === true;
}

/** Starts the helper with nexHEN at every boot (on), or stops that (off). */
export async function setNexhenAutoload(addr: string, on: boolean, opts?: RequestOptions): Promise<NexhenState> {
  return parseNexhen(
    obj(await request("/api/ps4/nexhen/autoload", { method: "POST", json: { addr, on }, timeoutMs: 120000, ...opts })),
  );
}

export async function stopHelper(addr: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/ps4/shutdown?addr=${encodeURIComponent(addr)}`, { method: "POST", ...opts });
}

/** Send the helper to the PS4's payload loader (on `port`; the engine's default, 9021, when left
 *  out). Long timeout: the loader can be slow to answer. */
export async function sendHelper(
  host: string,
  opts?: RequestOptions,
  port?: number,
  /** The person has agreed to what the engine refuses on its own: replacing a newer helper, or one
   *  another device is busy with. */
  confirmed = false,
): Promise<void> {
  const p = `${port ? `&port=${port}` : ""}${confirmed ? "&confirm=1" : ""}`;
  await request(`/api/payload/send?host=${encodeURIComponent(host)}${p}`, {
    method: "POST",
    timeoutMs: 30000,
    ...opts,
  });
}

export interface SentPayload {
  bytes: number;
  port: number;
}

/** Send a payload file on this computer (.elf or .bin) to the PS4's loader on `port`. One send
 *  at a time per PS4 (409 `busy`). Long timeout: the loader can be slow to answer. `raw`: the ELF
 *  loader as raw code, for a loader that knows no ELF files (only the engine's ELF loader files). */
export async function sendPayloadFile(
  addr: string,
  path: string,
  port: number,
  opts?: RequestOptions & { raw?: boolean },
): Promise<SentPayload> {
  const { raw, ...rest } = opts ?? {};
  const json = obj(
    await request("/api/ps4/payloads/send", {
      method: "POST",
      json: { addr, path, port, ...(raw ? { raw: true } : {}) },
      timeoutMs: 60000,
      ...rest,
    }),
  );
  return {
    bytes: typeof json.bytes === "number" ? json.bytes : 0,
    port: typeof json.port === "number" ? json.port : port,
  };
}

/** Send a payload's bytes (an ELF) to the PS4's loader on `port`. Never call it with none: the
 *  engine sends its own helper for an empty body. */
export async function sendPayloadBytes(
  addr: string,
  bytes: Uint8Array<ArrayBuffer>,
  port: number,
  opts?: RequestOptions,
): Promise<SentPayload> {
  if (bytes.length === 0) throw new EngineError("bad_response", "nothing to send");
  const json = obj(
    await request(`/api/payload/send?host=${encodeURIComponent(addr)}&port=${port}`, {
      method: "POST",
      bytes,
      timeoutMs: 60000,
      ...opts,
    }),
  );
  return { bytes: num(json.bytes) || bytes.length, port };
}

/** What the engine says about a newer release (the web UI; the app itself asks api/update.ts). */
export interface EngineUpdate {
  current: string;
  /** The newest release's version; null when nothing is published. */
  latest: string | null;
  newer: boolean;
  /** Its notes (markdown). */
  notes: string;
  /** The engine runs in a container: updated by pulling the new image. */
  docker: boolean;
  /** Friends in a Play Room now: updating ends their game. */
  friends: string[];
}

/** Whether a newer PS4Upload release is out (the engine asks GitHub and keeps the answer for an
 *  hour; `refresh` asks again unless it asked in the last 30 s). */
export async function checkForUpdate(refresh = false, opts?: RequestOptions): Promise<EngineUpdate> {
  const query = new URLSearchParams({ channel: "stable" });
  if (refresh) query.set("refresh", "1");
  const json = obj(await request(`/api/update/check?${query}`, { timeoutMs: 20000, ...opts }));
  const ok = json.prerelease !== true;
  const friends = Array.isArray(json.friends_playing) ? json.friends_playing.map(obj) : [];
  return {
    current: typeof json.current === "string" ? json.current : "",
    latest: ok && typeof json.latest === "string" && json.latest ? json.latest : null,
    newer: ok && json.newer === true,
    notes: typeof json.notes === "string" ? json.notes : "",
    docker: json.docker === true,
    friends: friends.flatMap((f) => (Array.isArray(f.friends) ? f.friends.filter((n): n is string => typeof n === "string") : [])),
  };
}

export interface FoundConsole {
  addr: string;
  name?: string;
  /** The ID the PS4 gives itself on the network (from its network card), the same at any
   *  address. */
  hostId?: string;
  /** Its firmware, like "9.00"; not known for one found by its helper alone. */
  firmware?: string;
  /** Its helper answers (true) or does not (false); left out by an engine that does not look. */
  helperRunning?: boolean;
  /** It is in rest mode. */
  resting?: boolean;
  /** The game or app open on it (its title id), as the PS4 itself says on the network. */
  runningTitle?: string;
}

/** Something the engine keeps by address that did not go along to a PS4's new one. */
export interface MoveLeft {
  /** `save_backups`, `schedules`, `remote_play` or `mesh_drives`. */
  store: string;
  /** The Mesh Drive's name. */
  name?: string;
  /** `exists` (the new address has its own), `linked` or `not_checked` (a drive), or an error's text. */
  why: string;
}

/** Tells the engine that the PS4 it knew at `from` answers at `to` now: what it keeps by address
 *  (automatic backups, scheduled tasks, Remote Play pairings, Mesh Drive folders) goes along.
 *  Answers what stayed behind, each with why. Refused (409), it moves nothing: `other_console`, or
 *  `busy` during a save backup. */
export async function moveConsole(from: string, to: string, opts?: RequestOptions): Promise<MoveLeft[]> {
  const json = obj(await request("/api/consoles/move", { method: "POST", json: { from, to }, ...opts }));
  return (Array.isArray(json.left) ? json.left : []).flatMap((l) => {
    const o = obj(l);
    const store = str(o, "store");
    return store ? [{ store, name: str(o, "name"), why: str(o, "why") ?? "" }] : [];
  });
}

/** Look for PS4s on the local network. */
export async function discoverConsoles(
  opts?: RequestOptions & {
    quick?: boolean;
    /** Told how many networks were looked on; not by an engine that does not say. */
    onSwept?: (networks: number) => void;
  },
): Promise<FoundConsole[]> {
  // quick: answers once one PS4 running the helper is found.
  const { quick, onSwept, ...rest } = opts ?? {};
  const json = await request(`/api/consoles/discover${quick ? "?quick=1" : ""}`, {
    timeoutMs: 20000,
    ...rest,
  });
  const list = Array.isArray(json)
    ? json
    : Array.isArray(obj(json).consoles)
      ? (obj(json).consoles as unknown[])
      : [];
  const { swept } = Array.isArray(json) ? {} as Record<string, unknown> : obj(json);
  if (Array.isArray(swept)) onSwept?.(swept.length);
  const out: FoundConsole[] = [];
  for (const item of list) {
    if (typeof item === "string") {
      if (!out.some((c) => c.addr === item)) out.push({ addr: item });
      continue;
    }
    const o = obj(item);
    const addr = str(o, "addr", "host", "ip", "address");
    if (!addr || out.some((c) => c.addr === addr)) continue;
    out.push({
      addr,
      name: str(o, "name", "host_name", "hostname"),
      hostId: str(o, "host_id", "hostId") || undefined,
      ...(str(o, "firmware") ? { firmware: str(o, "firmware") } : {}),
      ...(typeof o.helper_running === "boolean" ? { helperRunning: o.helper_running } : {}),
      ...(str(o, "status") === "standby" ? { resting: true } : {}),
      ...(str(o, "running_app_titleid") ? { runningTitle: str(o, "running_app_titleid") } : {}),
    });
  }
  return out;
}

/** "pro" or "ps4" from the helper's status: the i18n key of its name, or undefined for anything
 *  else (an older helper reports no model). */
export function modelNameKey(model: string | undefined): "model_pro" | "model_ps4" | undefined {
  const m = model?.trim().toLowerCase();
  if (m === "pro") return "model_pro";
  if (m === "ps4") return "model_ps4";
  return undefined;
}

export interface Volume {
  path: string;
  fs: string;
  total: number;
  free: number;
  writable: boolean;
  /** The partition's device (`/dev/da0s1`), when the helper says. */
  device?: string;
  /** The drive's own id: the same drive keeps it in any port. Absent when it has none, and from
   *  an engine that does not name drives. */
  driveId?: string;
  /** Why a USB or extended drive has no id; its presence says the drive can still be marked. */
  driveIdWhy?: string;
  /** The name the person gave this drive. */
  driveName?: string;
}

/** The PS4's storage: internal (/user, /data), USB drives (/mnt/usb0..7), extended storage. */
export async function getVolumes(
  addr: string,
  opts?: RequestOptions,
): Promise<Volume[]> {
  const json = obj(
    await request(`/api/ps4/volumes?addr=${encodeURIComponent(addr)}`, opts),
  );
  const list = Array.isArray(json.volumes) ? json.volumes : [];
  const out: Volume[] = [];
  for (const item of list) {
    const o = obj(item);
    const path = str(o, "path");
    if (!path) continue;
    out.push({
      path,
      fs: str(o, "fs") ?? "",
      total: num(o.total),
      free: num(o.free),
      writable: o.writable === true,
      ...(str(o, "device") ? { device: str(o, "device") } : {}),
      ...(str(o, "drive_id") ? { driveId: str(o, "drive_id") } : {}),
      ...(str(o, "drive_id_why") ? { driveIdWhy: str(o, "drive_id_why") } : {}),
      ...(str(o, "drive_name")?.trim() ? { driveName: str(o, "drive_name")?.trim() } : {}),
    });
  }
  return out;
}

/** What the console card shows: the internal storage (/user, else /data: the same disk) and each
 *  USB drive, in drive order. */
export function storageSummary(volumes: Volume[]): {
  internal?: Volume;
  usb: Volume[];
} {
  const internal =
    volumes.find((v) => v.path === "/user") ?? volumes.find((v) => v.path === "/data");
  const usb = volumes
    .filter((v) => /^\/mnt\/usb\d+$/.test(v.path))
    .sort((a, b) => a.path.localeCompare(b.path));
  return { internal, usb };
}

// ---------------------------------------------------------------- Files on the PS4

export type EntryKind = "file" | "dir" | "link";

export interface FsEntry {
  name: string;
  kind: EntryKind;
  size: number;
  /** Seconds since 1970, as the engine sends it (0 when unknown). */
  mtime: number;
}

export interface FsListing {
  path: string;
  entries: FsEntry[];
  /** More entries after these: ask again with offset = offset + entries.length. */
  more: boolean;
}

function num(v: unknown): number {
  return typeof v === "number" && Number.isFinite(v) ? v : 0;
}

function entry(v: unknown): FsEntry | null {
  const o = obj(v);
  const name = str(o, "name");
  if (!name) return null;
  const kind: EntryKind =
    o.kind === "dir" || o.kind === "link" ? o.kind : "file";
  return { name, kind, size: num(o.size), mtime: num(o.mtime) };
}

const q = encodeURIComponent;

export async function listDir(
  addr: string,
  path: string,
  offset = 0,
  limit = 200,
  opts?: RequestOptions,
): Promise<FsListing> {
  const json = obj(
    await request(
      `/api/ps4/fs/list?addr=${q(addr)}&path=${q(path)}&offset=${offset}&limit=${limit}`,
      { timeoutMs: 15000, ...opts },
    ),
  );
  const entries = Array.isArray(json.entries)
    ? json.entries.map(entry).filter((e): e is FsEntry => e !== null)
    : [];
  return { path: str(json, "path") ?? path, entries, more: json.more === true };
}

export async function statPath(
  addr: string,
  path: string,
  opts?: RequestOptions,
): Promise<FsEntry> {
  const json = await request(
    `/api/ps4/fs/stat?addr=${q(addr)}&path=${q(path)}`,
    opts,
  );
  return entry(json) ?? { name: path, kind: "file", size: 0, mtime: 0 };
}

export interface FreeSpace {
  free: number;
  total: number;
}

export async function freeSpace(
  addr: string,
  path: string,
  opts?: RequestOptions,
): Promise<FreeSpace> {
  const json = obj(
    await request(
      `/api/ps4/fs/freespace?addr=${q(addr)}&path=${q(path)}`,
      opts,
    ),
  );
  return { free: num(json.free), total: num(json.total) };
}

export async function makeDir(
  addr: string,
  path: string,
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/fs/mkdir", {
    method: "POST",
    json: { addr, path },
    ...opts,
  });
}

export async function renamePath(
  addr: string,
  from: string,
  to: string,
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/fs/rename", {
    // The PS4 first puts the files of a finished upload in their places.
    timeoutMs: 35_000,
    method: "POST",
    json: { addr, from, to },
    ...opts,
  });
}

/** Starts deleting `path` (a folder can take a while); follow the job with `listJobs`. */
export async function deletePath(
  addr: string,
  path: string,
  opts?: RequestOptions,
): Promise<string> {
  const json = obj(
    await request("/api/ps4/fs/delete", {
      method: "POST",
      json: { addr, path },
      timeoutMs: JOB_START_TIMEOUT_MS,
      ...opts,
    }),
  );
  const id = str(json, "job", "id");
  if (!id)
    throw new EngineError("bad_response", "/api/ps4/fs/delete: no job id");
  return id;
}

/** The URL that answers with the file's bytes (a browser download link, or fetched on desktop). */
/** Downloads read the PS4's system files too (Settings › Files & saves › System files; set by
 *  state/uploadSettings). */
let systemReads = false;
export function setDownloadSystemFiles(on: boolean): void {
  systemReads = on;
}

export function downloadUrl(
  addr: string,
  path: string,
  baseUrl = ENGINE_URL,
): string {
  return `${baseUrl}/api/ps4/fs/download?addr=${q(addr)}&path=${q(path)}${systemReads ? "&unsafe_read=1" : ""}`;
}

// ---------------------------------------------------------------- Search on the PS4

export interface SearchHit {
  path: string;
  name: string;
  kind: EntryKind;
  size: number;
  mtime: number;
}

export interface SearchStatus {
  id: string;
  state: "running" | "done" | "cancelled" | "failed";
  hits: SearchHit[];
  scanned: number;
  folders: number;
  unreadable: number;
  current: string;
  stoppedBy: "results" | "depth" | "time" | "scanned" | null;
  /** When it failed: the engine's words and reason token. */
  error?: string;
  reason?: string;
  elapsedMs: number;
}

/** Starts a search for names under `path` (a pattern with * and ?, or part of a name). The
 *  starting folder is checked first: a wrong folder or a helper that does not answer throws. */
export async function startSearch(
  addr: string,
  path: string,
  pattern: string,
  kind: "any" | "file" | "dir" = "any",
  opts?: RequestOptions,
): Promise<string> {
  const json = obj(
    await request("/api/ps4/search", {
      method: "POST",
      json: { addr, path, pattern, kind },
      timeoutMs: 15000,
      ...opts,
    }),
  );
  const id = str(json, "id");
  if (!id) throw new EngineError("bad_response", "/api/ps4/search: no id");
  return id;
}

const SEARCH_STATES = ["running", "done", "cancelled", "failed"] as const;
const STOPPED_BY = ["results", "depth", "time", "scanned"] as const;

export function parseSearch(v: unknown): SearchStatus {
  const o = obj(v);
  const state = SEARCH_STATES.find((s) => s === o.state) ?? "failed";
  const stoppedBy = STOPPED_BY.find((s) => s === o.stopped_by) ?? null;
  const hits: SearchHit[] = [];
  for (const h of Array.isArray(o.hits) ? o.hits : []) {
    const e = entry(h);
    const path = str(obj(h), "path");
    if (e && path) hits.push({ path, name: e.name, kind: e.kind, size: e.size, mtime: e.mtime });
  }
  return {
    id: str(o, "id") ?? "",
    state,
    hits,
    scanned: num(o.scanned),
    folders: num(o.folders),
    unreadable: num(o.unreadable),
    current: str(o, "current") ?? "",
    stoppedBy,
    error: str(o, "error"),
    reason: str(o, "reason"),
    elapsedMs: num(o.elapsed_ms),
  };
}

export async function searchStatus(id: string, opts?: RequestOptions): Promise<SearchStatus> {
  return parseSearch(await request(`/api/ps4/search/${q(id)}`, { quiet: true, ...opts }));
}

export async function cancelSearch(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/ps4/search/${q(id)}/cancel`, { method: "POST", ...opts });
}

// ---------------------------------------------------------------- Jobs on the PS4

export interface Job {
  id: string;
  kind: string;
  /** "queued" | "running" | "done" | "failed" | "cancelled" (anything else reads as running). */
  state: string;
  done: number;
  total: number;
  error?: string;
}

export async function listJobs(
  addr: string,
  opts?: RequestOptions,
): Promise<Job[]> {
  const json = obj(await request(`/api/ps4/jobs?addr=${q(addr)}`, opts));
  const list = Array.isArray(json.jobs) ? json.jobs : [];
  const out: Job[] = [];
  for (const item of list) {
    const o = obj(item);
    const id = str(o, "id");
    if (!id) continue;
    out.push({
      id,
      kind: str(o, "kind") ?? "",
      state: str(o, "state") ?? "running",
      done: num(o.done),
      total: num(o.total),
      error: str(o, "error"),
    });
  }
  return out;
}

export async function cancelJob(
  addr: string,
  id: string,
  opts?: RequestOptions,
): Promise<void> {
  await request(`/api/ps4/jobs/${q(id)}/cancel?addr=${q(addr)}`, {
    method: "POST",
    ...opts,
  });
}

// ---------------------------------------------------------------- Transfers (computer → PS4)

export type TransferState =
  "queued" | "running" | "paused" | "done" | "failed" | "cancelled";

export interface Transfer {
  id: string;
  addr: string;
  src: string;
  dest: string;
  state: TransferState;
  bytesDone: number;
  bytesTotal: number;
  filesDone: number;
  filesTotal: number;
  speedBps: number;
  error?: string;
  /** Why it failed, as the engine's token (`no_room`, `helper_not_running`, `source`...). */
  reason?: string;
  /** Who paused it, while it is paused: the person, or an upload sent now (it goes on by
   *  itself then). */
  pausedBy?: "user" | "send_now";
  /** Sent now: it goes ahead of the others. */
  sendNow?: boolean;
  /** Running, and nothing moved for a while (`stalledS` seconds). */
  stalled?: boolean;
  stalledS?: number;
  /** An archive extracted into `dest` on the way (`src` is the archive); unset for a plain file
   *  or folder upload. */
  archive?: ArchiveFormat;
  /** The upload job's id on the PS4. */
  jobId?: string;
  /** A copy from another PS4: that PS4's address (`src` is a path on it). */
  fromAddr?: string;
  /** Bytes the PS4 has received (`bytesDone` is what it has written to its drive). */
  bytesSent?: number;
  /** How fast the PS4 writes what it received, while running. */
  writtenBps?: number;
  /** What holds a running upload back, as the transfer measures it. */
  bottleneck?: Bottleneck;
  /** Files that were written to while they were being sent (the PS4 may have a mix of old and new),
   *  and the first of their names. */
  changedCount?: number;
  changedFiles?: string[];
  /** 1 MiB blocks that arrived damaged and were sent again, and files that arrived other than they
   *  were read and were sent again from their start. */
  damagedBlocks?: number;
  filesRestarted?: number;
}

/** What holds an upload back: the network, reading the files on this computer, the PS4's drive,
 *  the PS4 still creating files, or its full receive window. */
export type Bottleneck = "network" | "source" | "disk" | "workers" | "memory";
const BOTTLENECKS: readonly string[] = ["network", "source", "disk", "workers", "memory"];

export type ArchiveFormat = "zip" | "7z" | "rar" | "tar";

function archiveFormat(v: unknown): ArchiveFormat | undefined {
  return v === "zip" || v === "7z" || v === "rar" || v === "tar" ? v : undefined;
}

const TRANSFER_STATES: readonly string[] = [
  "queued",
  "running",
  "paused",
  "done",
  "failed",
  "cancelled",
];

export function parseTransfer(v: unknown): Transfer | null {
  const o = obj(v);
  const id = str(o, "id");
  if (!id) return null;
  const state =
    typeof o.state === "string" && TRANSFER_STATES.includes(o.state)
      ? o.state
      : "queued";
  return {
    id,
    addr: str(o, "addr") ?? "",
    src: str(o, "src") ?? "",
    dest: str(o, "dest") ?? "",
    state: state as TransferState,
    bytesDone: num(o.bytes_done),
    bytesTotal: num(o.bytes_total),
    filesDone: num(o.files_done),
    filesTotal: num(o.files_total),
    speedBps: num(o.speed_bps),
    error: str(o, "error"),
    reason: str(o, "reason"),
    archive: archiveFormat(o.archive),
    jobId: str(o, "job_id"),
    fromAddr: str(o, "from_addr"),
    pausedBy: o.paused_by === "user" || o.paused_by === "send_now" ? o.paused_by : undefined,
    sendNow: o.send_now === true,
    stalled: o.stalled === true,
    stalledS: num(o.stalled_s),
    bytesSent: typeof o.bytes_sent === "number" ? num(o.bytes_sent) : undefined,
    writtenBps: typeof o.written_bps === "number" ? num(o.written_bps) : undefined,
    bottleneck: typeof o.bottleneck === "string" && BOTTLENECKS.includes(o.bottleneck) ? (o.bottleneck as Bottleneck) : undefined,
    changedCount: num(o.changed_count),
    changedFiles: Array.isArray(o.changed_files) ? o.changed_files.filter((f): f is string => typeof f === "string") : [],
    damagedBlocks: num(o.damaged_blocks),
    filesRestarted: num(o.files_restarted),
  };
}

/** Settings › Uploads › "Start the queue when you add something" off: what the app adds waits,
 *  paused, for Start queue (state/uploadSettings sets it from the engine's setting). */
let holdNew = false;
export function setHoldNewWork(on: boolean): void {
  holdNew = on;
}
/** `{paused: true}` while new work is held, else nothing. */
function held(): { paused?: true } {
  return holdNew ? { paused: true } : {};
}

/** The files an upload of a file or folder on this computer sends (`more`: there are more than
 *  listed). Empty for an archive, a copy or a file on a network share. */
export async function transferFiles(
  id: string,
  limit = 200,
  opts?: RequestOptions,
): Promise<{ files: { path: string; size: number }[]; more: boolean }> {
  const o = obj(await request(`/api/transfers/${q(id)}/files?limit=${limit}`, opts));
  const files = (Array.isArray(o.files) ? o.files : [])
    .map((f) => obj(f))
    .filter((f) => typeof f.path === "string")
    .map((f) => ({ path: f.path as string, size: num(f.size) }));
  return { files, more: o.more === true };
}

/** Upload a local file or folder (`src`, a path on this computer) into the PS4 folder `dest`. */
export async function createTransfer(
  addr: string,
  src: string,
  dest: string,
  opts?: RequestOptions,
): Promise<string> {
  const json = obj(
    await request("/api/transfers", {
      method: "POST",
      json: { addr, src, dest, ...held() },
      ...opts,
    }),
  );
  const id = str(json, "id");
  if (!id) throw new EngineError("bad_response", "/api/transfers: no id");
  return id;
}

/** What extracting an archive into a PS4 folder would take (nothing is written). */
export interface ArchiveCheck {
  format: ArchiveFormat;
  files: number;
  /** The unpacked size. */
  bytes: number;
  /** Free space in the folder on the PS4; null when it could not be read. */
  freeBytes: number | null;
  /** null when the free space could not be read. */
  fits: boolean | null;
  /** Files left out: by the `excludes` patterns, plus links and devices in a tar. */
  leftOut: number;
}

/** The body of both archive calls; the password only when there is one, the patterns only when
 *  given. */
function archiveBody(addr: string, archive: string, dest: string, password?: string, excludes?: string[]) {
  return {
    addr,
    archive,
    dest,
    ...(password ? { password } : {}),
    ...(excludes ? { excludes } : {}),
  };
}

/** Read the archive `archive` (a path on this computer: a .zip, a .7z, a .rar's first part or a
 *  tar) and say what extracting it into the PS4 folder `dest` takes. `password`: a .rar's only.
 *  `excludes`: patterns over the archive's paths for files to leave out (`.DS_Store`, `*.esbak`,
 *  `.git/**`; with any `!pattern` only what matches one is kept). */
export async function checkArchive(
  addr: string,
  archive: string,
  dest: string,
  password?: string,
  opts?: RequestOptions,
  excludes?: string[],
): Promise<ArchiveCheck> {
  const json = obj(
    await request("/api/transfers/archive/check", {
      method: "POST",
      json: archiveBody(addr, archive, dest, password, excludes),
      ...opts,
    }),
  );
  const format = archiveFormat(json.format);
  if (!format) throw new EngineError("bad_response", "/api/transfers/archive/check: no format");
  return {
    format,
    files: num(json.files),
    bytes: num(json.bytes),
    freeBytes: typeof json.free_bytes === "number" ? json.free_bytes : null,
    fits: typeof json.fits === "boolean" ? json.fits : null,
    leftOut: num(json.left_out),
  };
}

/** Upload the archive `archive` and extract it into the PS4 folder `dest` on the way (files with
 *  the same names are replaced). A transfer like {@link createTransfer}'s. `excludes`: as for
 *  {@link checkArchive}. */
export async function createArchiveTransfer(
  addr: string,
  archive: string,
  dest: string,
  password?: string,
  opts?: RequestOptions,
  excludes?: string[],
): Promise<string> {
  const json = obj(
    await request("/api/transfers/archive", {
      method: "POST",
      json: { ...archiveBody(addr, archive, dest, password, excludes), ...held() },
      ...opts,
    }),
  );
  const id = str(json, "id");
  if (!id) throw new EngineError("bad_response", "/api/transfers/archive: no id");
  return id;
}

export async function listTransfers(
  opts?: RequestOptions,
): Promise<Transfer[]> {
  const json = obj(await request("/api/transfers", opts));
  const list = Array.isArray(json.transfers) ? json.transfers : [];
  return list.map(parseTransfer).filter((t): t is Transfer => t !== null);
}

export async function cancelTransfer(
  id: string,
  opts?: RequestOptions,
): Promise<void> {
  await request(`/api/transfers/${q(id)}/cancel`, { method: "POST", ...opts });
}

export async function retryTransfer(
  id: string,
  opts?: RequestOptions,
): Promise<void> {
  await request(`/api/transfers/${q(id)}/retry`, { method: "POST", ...opts });
}

// ---------------------------------------------------------------- Bug report

export interface BugReport {
  /** Where the zip was written, on the computer (or phone) the engine runs on. */
  path: string;
  name: string;
  bytes: number;
}

/** A report made before, as a download from the engine: for a page in a browser and for the phone
 *  app, whose reports lie where the person cannot reach them. */
export function bugReportFileUrl(name: string, baseUrl = ENGINE_URL): string {
  return `${baseUrl}/api/bugreport/file?name=${encodeURIComponent(name)}`;
}

export async function createBugReport(
  input: {
    addr?: string;
    whatHappened?: string;
    appLog?: string[];
    /** Pictures to put in the zip (PNG, JPEG, WebP or GIF), base64 without a data: header. */
    screenshots?: { name: string; base64: string }[];
    /** Unix ms: only engine log lines from then on. */
    sinceMs?: number;
    /** This app's version: the engine knows only its own. */
    appVersion?: string;
    /** One line about the device the app runs on (lib/deviceLine). */
    device?: string;
  },
  opts?: RequestOptions,
): Promise<BugReport> {
  const body: Record<string, unknown> = {};
  if (input.appVersion) body.app_version = input.appVersion;
  if (input.device) body.device = input.device;
  if (input.sinceMs !== undefined) body.since_ms = Math.floor(input.sinceMs);
  if (input.addr) body.addr = input.addr;
  if (input.whatHappened) body.what_happened = input.whatHappened;
  if (input.appLog) body.app_log = input.appLog;
  if (input.screenshots?.length)
    body.screenshots = input.screenshots.map((s) => ({ name: s.name, data_base64: s.base64 }));
  // Reaching the PS4 for its logs can take a while.
  const json = obj(
    await request("/api/bugreport", {
      method: "POST",
      json: body,
      timeoutMs: 60000,
      ...opts,
    }),
  );
  const path = str(json, "path");
  if (!path) throw new EngineError("bad_response", "/api/bugreport: no path");
  return {
    path,
    name: str(json, "name") ?? path.replace(/^.*[\\/]/, ""),
    bytes: num(json.bytes),
  };
}

/** An error as a question to paste into an AI app: the engine adds the log around it and takes
 *  addresses, names and keys out. Nothing is sent anywhere. */
export async function getAiHelpText(
  input: {
    title: string;
    detail?: string;
    appVersion?: string;
    platform?: string;
    helperVersion?: string;
    firmware?: string;
    appLog?: { ts: number; level: string; message: string }[];
  },
  opts?: RequestOptions,
): Promise<string> {
  const json = obj(
    await request("/api/bugreport/ai-help", {
      method: "POST",
      json: {
        title: input.title,
        detail: input.detail,
        app_version: input.appVersion,
        platform: input.platform,
        helper_version: input.helperVersion,
        firmware: input.firmware,
        app_log: input.appLog,
      },
      timeoutMs: 5000,
      ...opts,
    }),
  );
  const text = str(json, "text");
  if (!text) throw new EngineError("bad_response", "/api/bugreport/ai-help: no text");
  return text;
}

// ---------------------------------------------------------------- Logs

export type LogLevel = "error" | "warn" | "info" | "debug" | "trace";

const LOG_LEVELS: readonly string[] = [
  "error",
  "warn",
  "info",
  "debug",
  "trace",
];

export interface EngineLogLine {
  /** Milliseconds since 1970. */
  ts: number;
  level: LogLevel;
  source: string;
  message: string;
}

/** Whether the engine writes detailed logs (they turn off by themselves after a day). */
export async function getDetailedLogs(opts?: RequestOptions): Promise<boolean> {
  return obj(await request("/api/logs/level", opts)).detailed === true;
}

export async function setDetailedLogs(detailed: boolean, opts?: RequestOptions): Promise<boolean> {
  return obj(await request("/api/logs/level", { method: "POST", json: { detailed }, ...opts })).detailed === true;
}

/** The engine's own recent log lines, oldest first. */
export async function getRecentLogs(
  limit = 500,
  opts?: RequestOptions,
): Promise<EngineLogLine[]> {
  const json = obj(
    await request(`/api/logs/recent?limit=${limit}`, {
      timeoutMs: 4000,
      ...opts,
    }),
  );
  const list = Array.isArray(json.lines) ? json.lines : [];
  const out: EngineLogLine[] = [];
  for (const item of list) {
    const o = obj(item);
    const level =
      typeof o.level === "string" && LOG_LEVELS.includes(o.level)
        ? o.level
        : "info";
    out.push({
      ts: num(o.ts),
      level: level as LogLevel,
      source: str(o, "source") ?? "",
      message: typeof o.message === "string" ? o.message : "",
    });
  }
  return out;
}

/** The helper's logs on the PS4: startup.log, stderr.log, ava1_events.log. */
export type HelperLogFile = "startup" | "stderr" | "events";

export interface HelperLog {
  file: HelperLogFile;
  /** Where it is on the PS4. */
  path: string;
  /** The whole file's size; `text` is its end. */
  size: number;
  text: string;
  /** Only the end of the file is in `text`. */
  truncated: boolean;
}

/** The end of one of the helper's logs (at most `tail` bytes). */
export async function getHelperLog(
  addr: string,
  file: HelperLogFile,
  tail = 65536,
  opts?: RequestOptions,
): Promise<HelperLog> {
  const json = obj(
    await request(`/api/ps4/logs?addr=${q(addr)}&file=${file}&tail=${tail}`, {
      timeoutMs: 15000,
      ...opts,
    }),
  );
  return {
    file,
    path: str(json, "path") ?? "",
    size: num(json.size),
    text: typeof json.text === "string" ? json.text : "",
    truncated: json.truncated === true,
  };
}

// ---------------------------------------------------------------- Games on the PS4

export interface GameAddOn {
  contentId: string;
  title: string;
}

export interface Game {
  titleId: string;
  name: string;
  contentId: string;
  /** The version that runs (a patch's when one is installed). */
  version: string;
  kind: "game" | "app";
  category: string;
  size: number;
  /** "2026-01-15 08:12:34" as the PS4 keeps it ("" when unknown). */
  installedAt: string;
  location: "internal" | "extended";
  addOns: GameAddOn[];
}

export function parseGame(v: unknown): Game | null {
  const o = obj(v);
  const titleId = str(o, "title_id");
  if (!titleId) return null;
  const addOns: GameAddOn[] = [];
  if (Array.isArray(o.add_ons)) {
    for (const a of o.add_ons) {
      const ao = obj(a);
      const contentId = str(ao, "content_id") ?? "";
      const title = str(ao, "title") ?? "";
      if (contentId || title) addOns.push({ contentId, title });
    }
  }
  return {
    titleId,
    name: str(o, "name") ?? titleId,
    contentId: str(o, "content_id") ?? "",
    version: str(o, "version") ?? "",
    kind: o.kind === "app" ? "app" : "game",
    category: str(o, "category") ?? "",
    size: num(o.size),
    installedAt: str(o, "installed_at") ?? "",
    location: o.location === "extended" ? "extended" : "internal",
    addOns,
  };
}

/** The games and apps installed on the PS4, newest install first. `refresh` reads the PS4's
 *  lists again instead of the engine's copy. */
export async function listGames(
  addr: string,
  refresh = false,
  opts?: RequestOptions,
): Promise<Game[]> {
  const json = obj(
    await request(
      `/api/ps4/games?addr=${q(addr)}${refresh ? "&refresh=1" : ""}`,
      {
        timeoutMs: 30000,
        ...opts,
      },
    ),
  );
  const list = Array.isArray(json.games) ? json.games : [];
  return list.map(parseGame).filter((g): g is Game => g !== null);
}

/** The title's icon (PNG); the engine answers 404 when it has none. */
export function gameIconUrl(
  addr: string,
  titleId: string,
  baseUrl = ENGINE_URL,
): string {
  return `${baseUrl}/api/ps4/games/icon?addr=${q(addr)}&title_id=${q(titleId)}`;
}

/** The large picture behind a game on the PS4's home screen; not every game has one. */
export function gameBackUrl(addr: string, titleId: string): string {
  return `${gameIconUrl(addr, titleId)}&kind=back`;
}

export async function launchApp(
  addr: string,
  titleId: string,
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/apps/launch", {
    method: "POST",
    json: { addr, title_id: titleId },
    timeoutMs: 20000,
    ...opts,
  });
}

/** Close the game or app running on the PS4 (unsaved progress is lost). */
export async function stopApp(
  addr: string,
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/apps/stop", {
    method: "POST",
    json: { addr },
    timeoutMs: 20000,
    ...opts,
  });
}

/** Whether a game or app is open on the PS4 (the helper tells only that, and its app id). */
export interface RunningApp {
  running: boolean;
  appId: number;
  /** The game's title ID (CUSA12345), where the helper tells it. */
  titleId?: string;
}

export async function getRunningApp(
  addr: string,
  opts?: RequestOptions,
): Promise<RunningApp> {
  const json = obj(
    await request(`/api/ps4/apps/running?addr=${q(addr)}`, opts),
  );
  // Null: the PS4 did not say. An answer that did not come, never "no game is open".
  if (json.running === null) throw new EngineError("bad_response", "the PS4 did not say whether a game is open");
  const titleId = typeof json.title_id === "string" && json.title_id ? json.title_id : undefined;
  return { running: json.running === true, appId: num(json.app_id), ...(titleId ? { titleId } : {}) };
}

/** Rest mode, a reboot or power off. A reboot or power off ends the jailbreak. */
export type PowerOp = "rest" | "reboot" | "off";

export async function powerControl(addr: string, op: PowerOp, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/power", {
    method: "POST",
    json: { addr, op },
    timeoutMs: 20000,
    ...opts,
  });
}

/** Starts the PS4's idle time again, so it does not rest by itself. False when this PS4 or its
 *  helper cannot. */
export async function powerTick(addr: string): Promise<boolean> {
  const json = obj(await request("/api/ps4/power/tick", { method: "POST", json: { addr }, quiet: true }));
  return json.ok === true;
}

/** The engine or the helper can't do this yet: a route the engine doesn't know (404 with no
 *  reason, or `no_route` from one that serves the app too), 501, or the helper's `unsupported`. */
export function needsNewerHelper(err: unknown): boolean {
  if (!(err instanceof EngineError) || err.kind !== "http") return false;
  if (err.reason === "unsupported") return true;
  if (err.status === 501) return true;
  return err.status === 404 && (!err.reason || err.reason === "no_route");
}

// ---------------------------------------------------------------- Installing packages

/** "PS4GD" (game or app), "PS4AC" (add-on), "PS4AL" (add-on licence), "PS4DP" (update). */
export type PackageType = "PS4GD" | "PS4AC" | "PS4AL" | "PS4DP";

const PACKAGE_TYPES: readonly string[] = ["PS4GD", "PS4AC", "PS4AL", "PS4DP"];

export interface InstallStarted {
  /** The PS4's install task, for `installStatus`. */
  task: string;
  contentId: string;
  titleId: string;
  /** null when the engine sent a type the app doesn't know. */
  type: PackageType | null;
  size: number;
  /** The package is an update. */
  patch: boolean;
}

/** A number the engine may send as a number or as a decimal string. */
function numLike(v: unknown): number {
  if (typeof v === "string" && v.trim() !== "") {
    const n = Number(v);
    return Number.isFinite(n) ? n : 0;
  }
  return num(v);
}

function flag(v: unknown): boolean {
  return v === true || v === 1 || v === "1" || v === "true";
}

function parseInstallStarted(route: string, v: unknown): InstallStarted {
  const o = obj(v);
  const task = str(o, "task");
  if (!task) throw new EngineError("bad_response", `${route}: no task`);
  const contentId = str(o, "content_id") ?? "";
  const type =
    typeof o.type === "string" && PACKAGE_TYPES.includes(o.type)
      ? (o.type as PackageType)
      : null;
  return {
    task,
    contentId,
    titleId:
      str(o, "title_id") ??
      (contentId.length >= 16 ? contentId.slice(7, 16) : ""),
    type,
    size: numLike(o.size),
    patch: flag(o.patch),
  };
}

/** Stream & install: the PS4 downloads `src` (a .pkg on this computer) from the engine and
 *  installs it; follow it with `installStatus`. The PS4 saying no is a 409 `refused` with its
 *  code in `EngineError.code`. */
export async function streamInstall(
  addr: string,
  src: string,
  opts?: RequestOptions,
): Promise<InstallStarted> {
  const route = "/api/ps4/install/stream";
  return parseInstallStarted(
    route,
    await request(route, {
      method: "POST",
      json: { addr, src },
      timeoutMs: 60000,
      ...opts,
    }),
  );
}

/** Install a .pkg already on the PS4 (`path` on the PS4). Same answers as `streamInstall`. */
export async function installFromConsole(
  addr: string,
  path: string,
  opts?: RequestOptions,
): Promise<InstallStarted> {
  const route = "/api/ps4/install";
  return parseInstallStarted(
    route,
    await request(route, {
      method: "POST",
      json: { addr, path },
      timeoutMs: 60000,
      ...opts,
    }),
  );
}

export interface InstallStatus {
  task: string;
  transferred: number;
  length: number;
  /** "0x00000000" while all is well; anything else is the PS4's code for what went wrong. */
  error: string;
  /** Seconds left as the PS4 guesses them (0 when it doesn't say). */
  restSec: number;
  preparing: boolean;
  localCopy: boolean;
}

export async function installStatus(
  addr: string,
  task: string,
  opts?: RequestOptions,
): Promise<InstallStatus> {
  const json = obj(
    await request(`/api/ps4/install/status?addr=${q(addr)}&task=${q(task)}`, {
      timeoutMs: 15000,
      ...opts,
    }),
  );
  return {
    task: str(json, "task") ?? task,
    transferred: numLike(json.transferred),
    length: numLike(json.length),
    error: str(json, "error") ?? "0x00000000",
    restSec: numLike(json.rest_sec),
    preparing: flag(json.preparing),
    localCopy: flag(json.local_copy),
  };
}

/** Remove a title from the PS4: "game" (the game with its update and add-ons; save data stays)
 *  or "patch" (only its update). Not installed: 404 `not_found`. */
export async function uninstall(
  addr: string,
  titleId: string,
  what: "game" | "patch" = "game",
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/uninstall", {
    method: "POST",
    json: { addr, title_id: titleId, what },
    timeoutMs: 60000,
    ...opts,
  });
}

// ---------------------------------------------------------------- Save data

export interface SaveEntry {
  name: string;
  size: number;
  /** false: the save's image or its key is missing. */
  complete: boolean;
  /** When the newest of the save's files changed, in seconds since 1970; left out when the
   *  engine does not say. */
  mtime?: number;
}

/** One game's saves for one PS4 user. */
export interface SaveTitle {
  user: string;
  titleId: string;
  size: number;
  saves: SaveEntry[];
}

/** Every game that has saves on the PS4, for each user. */
export async function listSaves(
  addr: string,
  opts?: RequestOptions,
): Promise<SaveTitle[]> {
  const json = obj(
    await request(`/api/ps4/saves?addr=${q(addr)}`, { timeoutMs: 30000, ...opts }),
  );
  const list = Array.isArray(json.titles) ? json.titles : [];
  const out: SaveTitle[] = [];
  for (const item of list) {
    const o = obj(item);
    const titleId = str(o, "title_id");
    if (!titleId) continue;
    const saves: SaveEntry[] = [];
    for (const s of Array.isArray(o.saves) ? o.saves : []) {
      const so = obj(s);
      const name = str(so, "name");
      if (!name) continue;
      const mtime = num(so.mtime);
      saves.push({ name, size: num(so.size), complete: so.complete !== false, ...(mtime > 0 ? { mtime } : {}) });
    }
    out.push({ user: str(o, "user") ?? "", titleId, size: num(o.size), saves });
  }
  return out;
}

export interface SaveBackup {
  titleId: string;
  /** The folder on this computer the saves were copied into. */
  folder: string;
  files: number;
  bytes: number;
}

/** Copy every save of a game to this computer: into `dest`, or the engine's own data folder when
 *  it is left out. A game with no saves: 404 `not_found`. */
export async function backupSaves(
  addr: string,
  titleId: string,
  dest?: string,
  opts?: RequestOptions,
): Promise<SaveBackup> {
  const json = obj(
    await request("/api/ps4/saves/backup", {
      method: "POST",
      json: dest ? { addr, title_id: titleId, dest } : { addr, title_id: titleId },
      timeoutMs: 600000,
      ...opts,
    }),
  );
  return {
    titleId: str(json, "title_id") ?? titleId,
    folder: str(json, "folder") ?? "",
    files: num(json.files),
    bytes: num(json.bytes),
  };
}

/** How far a running backup of a game has got. */
export interface SaveBackupProgress {
  running: boolean;
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
}

/** How far the backup `backupSaves` started for this game has got (`running: false` once over).
 *  An engine without the route answers 404: treat that as "no figures". */
export async function backupSavesProgress(
  addr: string,
  titleId: string,
  opts?: RequestOptions,
): Promise<SaveBackupProgress> {
  const q = new URLSearchParams({ addr, title_id: titleId });
  const json = obj(await request(`/api/ps4/saves/backup/progress?${q}`, { ...opts }));
  return {
    running: json.running === true,
    filesDone: num(json.files_done),
    filesTotal: num(json.files_total),
    bytesDone: num(json.bytes_done),
    bytesTotal: num(json.bytes_total),
  };
}

export interface SaveRestore {
  titleId: string;
  /** The folder on this computer that keeps the PS4's saves as they were before the restore. */
  safetyBackup: string;
  /** The uploads that put the saves back: follow them with `listTransfers`. */
  transfers: string[];
  /** The PS4 users whose saves are being put back. */
  users: string[];
  /** Users in the backup that were left out, and why (the engine's words). */
  skipped: { user: string; why: string }[];
}

/** Put a backup's saves back on the PS4, over the game's saves there now; a copy of those is kept
 *  first (`safetyBackup`). `folder` is one backup made by the app. A game running: 409
 *  `game_running`; no saves that fit a user on the PS4: 400 `nothing_to_restore`. */
export async function restoreSaves(
  addr: string,
  titleId: string,
  folder: string,
  opts?: RequestOptions,
): Promise<SaveRestore> {
  const json = obj(
    await request("/api/ps4/saves/restore", {
      method: "POST",
      json: { addr, title_id: titleId, folder },
      timeoutMs: 600000,
      ...opts,
    }),
  );
  return parseRestore(json, titleId);
}

/** A restore's answer (saves/restore, saves/usb/import, saves/copy-to). */
function parseRestore(json: Record<string, unknown>, titleId: string): SaveRestore {
  const strings = (v: unknown): string[] =>
    Array.isArray(v) ? v.filter((x): x is string => typeof x === "string" && x !== "") : [];
  const skipped: { user: string; why: string }[] = [];
  for (const v of Array.isArray(json.skipped) ? json.skipped : []) {
    const o = obj(v);
    const user = str(o, "user");
    if (user) skipped.push({ user, why: str(o, "why") ?? "" });
  }
  return {
    titleId: str(json, "title_id") ?? titleId,
    safetyBackup: str(json, "safety_backup") ?? "",
    transfers: strings(json.transfers),
    users: strings(json.users),
    skipped,
  };
}

// ---------------------------------------------------------------- Temperatures

/** Celsius; null when the PS4 does not say. */
export interface Temps {
  cpu: number | null;
  soc: number | null;
  /** How busy the processor is, in whole percent; left out when the engine or helper does not
   *  say. */
  cpuUsage?: number;
}

function temp(v: unknown): number | null {
  return typeof v === "number" && Number.isFinite(v) ? Math.round(v) : null;
}

/** The PS4's CPU and SoC temperatures. An older helper: 501 `unsupported` (`needsNewerHelper`). */
export async function getTemps(addr: string, opts?: RequestOptions): Promise<Temps> {
  const json = obj(await request(`/api/ps4/temps?addr=${q(addr)}`, opts));
  const usage = temp(json.cpu_usage_pct);
  return {
    cpu: temp(json.cpu),
    soc: temp(json.soc),
    ...(usage !== null && usage >= 0 && usage <= 100 ? { cpuUsage: usage } : {}),
  };
}

// ---------------------------------------------------------------- Cheats and patches (GoldHEN)

/** A cheat file GoldHEN reads for one game version. */
export interface CheatFile {
  file: string;
  /** "json", "shn" or "mc4". */
  format: string;
  /** The game version the file is for ("01.07"). */
  version: string;
  /** The file is for the version installed now. */
  matches: boolean;
}

/** An installed game that has a cheat or patch file. */
export interface CheatGame {
  titleId: string;
  name: string;
  /** The installed version. */
  version: string;
  cheats: CheatFile[];
  /** It has a patch file (one file for every version). */
  patch: boolean;
}

export interface CheatsList {
  /** false: neither GoldHEN's folder nor nexHEN's is on this PS4. */
  goldhen: boolean;
  games: CheatGame[];
}

/** The installed games that have a GoldHEN cheat or patch file. */
export async function listCheats(
  addr: string,
  opts?: RequestOptions,
): Promise<CheatsList> {
  const json = obj(
    await request(`/api/ps4/cheats?addr=${q(addr)}`, { timeoutMs: 30000, ...opts }),
  );
  const games: CheatGame[] = [];
  for (const item of Array.isArray(json.games) ? json.games : []) {
    const o = obj(item);
    const titleId = str(o, "title_id");
    if (!titleId) continue;
    const cheats: CheatFile[] = [];
    for (const c of Array.isArray(o.cheats) ? o.cheats : []) {
      const co = obj(c);
      const file = str(co, "file");
      if (!file) continue;
      cheats.push({
        file,
        format: str(co, "format") ?? "",
        version: str(co, "version") ?? "",
        matches: co.matches === true,
      });
    }
    games.push({
      titleId,
      name: str(o, "name") ?? titleId,
      version: str(o, "version") ?? "",
      cheats,
      patch: o.patch === true,
    });
  }
  return { goldhen: json.goldhen !== false || json.nexhen === true, games };
}

/** Deletes a game's cheat files from the PS4 (its patch stays), or only `file`. Refused with the
 *  reason `cheats_on` while one of their cheats is on in the running game. */
export async function removeCheats(addr: string, titleId: string, file?: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/cheats/remove", {
    method: "POST",
    json: { addr, title_id: titleId, ...(file === undefined ? {} : { file }) },
    timeoutMs: 120000,
    ...opts,
  });
}

export interface CheatAdded {
  /** The transfer that copies it (follow it in `listTransfers`). */
  id: string;
  /** The PS4 folder it goes to. */
  dest: string;
  titleId: string;
  /** The game version a cheat file is for; undefined for a patch. */
  version?: string;
  format: string;
}

/** Copy a cheat or patch file (`src`, a path on this computer) to GoldHEN's folder. A name GoldHEN
 *  would not read: 400 `bad_name`. */
export async function addCheatFile(
  addr: string,
  src: string,
  opts?: RequestOptions,
): Promise<CheatAdded> {
  const json = obj(
    await request("/api/ps4/cheats/add", { method: "POST", json: { addr, src }, ...opts }),
  );
  const id = str(json, "id");
  if (!id) throw new EngineError("bad_response", "/api/ps4/cheats/add: no id");
  return {
    id,
    dest: str(json, "dest") ?? "",
    titleId: str(json, "title_id") ?? "",
    version: str(json, "version"),
    format: str(json, "format") ?? "",
  };
}

// ---------------------------------------------------------------- Package library (this computer)

export type LibraryKind = "game" | "update" | "addon" | "other";
export type OnPs4 = "not_installed" | "installed" | "newer" | "older_or_same" | "needs_game";

const ON_PS4: readonly OnPs4[] = ["not_installed", "installed", "newer", "older_or_same", "needs_game"];

/** A .pkg file found in a folder on this computer. */
export interface LibraryPackage {
  path: string;
  file: string;
  size: number;
  contentId: string;
  titleId: string;
  title: string;
  kind: LibraryKind;
  version: string;
  category: string;
  /** param.sfo APP_VER ("" when it has none). */
  appVer: string;
  /** param.sfo VERSION: the package's own version ("" when it has none). */
  pkgVer: string;
  /** The PS4 system software it needs ("5.05"; "" when it doesn't say). */
  systemVer: string;
  /** The installer's type: PS4GD, PS4AC, PS4AL, PS4DP ("" for another). */
  contentType: string;
  /** It carries an icon the engine can serve (packageIconUrl). */
  hasIcon: boolean;
  /** How it compares with the PS4; undefined when the scan was made without one. */
  onPs4?: OnPs4;
}

/** One package object from the engine (scan or details), or null without a path. */
export function parsePackage(v: unknown): LibraryPackage | null {
  const o = obj(v);
  const path = str(o, "path");
  if (!path) return null;
  const kind = o.kind;
  const onPs4 = ON_PS4.find((s) => s === o.on_ps4);
  return {
    path,
    file: str(o, "file") ?? path.split(/[\\/]/).pop() ?? path,
    size: num(o.size),
    contentId: str(o, "content_id") ?? "",
    titleId: str(o, "title_id") ?? "",
    title: str(o, "title") ?? "",
    kind: kind === "game" || kind === "update" || kind === "addon" ? kind : "other",
    version: str(o, "version") ?? "",
    category: str(o, "category") ?? "",
    appVer: str(o, "app_ver") ?? "",
    pkgVer: str(o, "pkg_ver") ?? "",
    systemVer: str(o, "system_ver") ?? "",
    contentType: str(o, "content_type") ?? "",
    hasIcon: o.has_icon === true,
    ...(onPs4 ? { onPs4 } : {}),
  };
}

/** A package already on the PS4: on a drive plugged into it, or a copy on its own storage. */
export interface ConsolePackage extends LibraryPackage {
  /** "/mnt/usb0", "/mnt/ext0" or "/data". */
  drive: string;
  /** Why its header could not be read ("" when it was). */
  unread: string;
  /** A package in parts: its files, the first one (its `path`) first. Empty for one file. */
  parts: string[];
}

/** The packages on the PS4's drives and in its /data, each compared with what is installed. */
export async function consolePackages(addr: string, opts?: RequestOptions): Promise<ConsolePackage[]> {
  const json = obj(await request(`/api/ps4/packages?addr=${q(addr)}`, { timeoutMs: 240000, ...opts }));
  const out: ConsolePackage[] = [];
  for (const item of Array.isArray(json.packages) ? json.packages : []) {
    const p = parsePackage(item);
    const o = obj(item);
    const parts = Array.isArray(o.parts) ? o.parts.filter((x): x is string => typeof x === "string") : [];
    if (p) out.push({ ...p, drive: str(o, "drive") ?? "", unread: str(o, "unread") ?? "", parts });
  }
  return out;
}

export interface LibraryScan {
  dir: string;
  packages: LibraryPackage[];
  /** Files that could not be read, and the engine's words why. */
  unreadable: { path: string; why: string }[];
  /** Only the first 5000 packages were read. */
  truncated: boolean;
  /** The packages were compared with a PS4. */
  ps4: boolean;
}

/** The .pkg files in `dir` (a folder on this computer) and its subfolders; with `addr`, each one
 *  compared with what that PS4 has installed. */
export async function scanLibrary(
  dir: string,
  addr?: string,
  opts?: RequestOptions,
): Promise<LibraryScan> {
  const json = obj(
    await request(`/api/library/scan?dir=${q(dir)}${addr ? `&addr=${q(addr)}` : ""}`, {
      timeoutMs: 180000,
      ...opts,
    }),
  );
  const packages: LibraryPackage[] = [];
  for (const item of Array.isArray(json.packages) ? json.packages : []) {
    const p = parsePackage(item);
    if (p) packages.push(p);
  }
  const unreadable: { path: string; why: string }[] = [];
  for (const item of Array.isArray(json.unreadable) ? json.unreadable : []) {
    const o = obj(item);
    const path = str(o, "path");
    if (path) unreadable.push({ path, why: str(o, "why") ?? "" });
  }
  return {
    dir: str(json, "dir") ?? dir,
    packages,
    unreadable,
    truncated: json.truncated === true,
    ps4: json.ps4 === true,
  };
}

// ---------------------------------------------------------------- Screenshots and video clips

export type CaptureKind = "photo" | "video";

export interface Capture {
  path: string;
  name: string;
  kind: CaptureKind;
  /** The folder it is in on the PS4 (the game's name); "" when there is none. */
  game: string;
  size: number;
  mtime: number;
  location: "internal" | "usb";
  /** The app can delete it: a copy on a USB drive, or one in the PS4's own capture folders. */
  deletable: boolean;
}

export interface CaptureList {
  items: Capture[];
  truncated: boolean;
}

export function parseCapture(v: unknown): Capture | null {
  const o = obj(v);
  const path = str(o, "path");
  const kind = o.kind;
  if (!path || (kind !== "photo" && kind !== "video")) return null;
  return {
    path,
    name: str(o, "name") ?? path.slice(path.lastIndexOf("/") + 1),
    kind,
    game: str(o, "game") ?? "",
    size: num(o.size),
    mtime: num(o.mtime),
    location: o.location === "usb" ? "usb" : "internal",
    deletable: o.deletable === true,
  };
}

/** The screenshots and video clips on the PS4, newest first. */
export async function listCaptures(addr: string, opts?: RequestOptions): Promise<CaptureList> {
  const json = obj(await request(`/api/ps4/captures?addr=${q(addr)}`, { timeoutMs: 60000, ...opts }));
  const list = Array.isArray(json.items) ? json.items : [];
  return {
    items: list.map(parseCapture).filter((c): c is Capture => c !== null),
    truncated: json.truncated === true,
  };
}

/** One capture's delete, as the engine answers it. */
export interface CaptureDeleteResult {
  path: string;
  ok: boolean;
  /** Why it was not deleted (`not_allowed`, or the PS4's reason). */
  error?: string;
  /** Files the PS4 keeps beside it (its small picture, its `.dat`) that stayed. */
  extraFailed: { path: string; error: string }[];
}

/** Deletes captures the list gave, each with what the PS4 keeps beside it; one result per path,
 *  in order. Each delete waits for the PS4, so a long list takes a while. */
export async function deleteCaptures(addr: string, paths: string[], opts?: RequestOptions): Promise<CaptureDeleteResult[]> {
  const json = obj(
    await request("/api/ps4/captures/delete", { method: "POST", json: { addr, paths }, timeoutMs: 60000 + paths.length * 30000, ...opts }),
  );
  const list = Array.isArray(json.results) ? json.results : [];
  return list.map((v): CaptureDeleteResult => {
    const o = obj(v);
    const extra = Array.isArray(o.extra_failed) ? o.extra_failed : [];
    return {
      path: str(o, "path") ?? "",
      ok: o.ok === true,
      error: str(o, "error"),
      extraFailed: extra.map((e) => {
        const x = obj(e);
        return { path: str(x, "path") ?? "", error: str(x, "error") ?? "" };
      }),
    };
  });
}

/** A capture's bytes: shown in place, or as a download (`download`). */
export function captureFileUrl(addr: string, path: string, download = false, baseUrl = ENGINE_URL): string {
  return `${baseUrl}/api/ps4/captures/file?addr=${q(addr)}&path=${q(path)}${download ? "&download=1" : ""}`;
}

/** A screenshot to show small (kept on the engine's computer once read). */
export function captureThumbUrl(addr: string, path: string, baseUrl = ENGINE_URL): string {
  return `${baseUrl}/api/ps4/captures/thumb?addr=${q(addr)}&path=${q(path)}`;
}

// ---------------------------------------------------------------- Background scans of a PS4 folder

export type ScanState = "running" | "done" | "cancelled" | "failed";

/** A background walk (disk usage, the cleanup scan) as the engine reports it. */
export interface ScanStatus {
  id: string;
  path: string;
  state: ScanState;
  dirsScanned: number;
  files: number;
  bytes: number;
  skipped: number;
  elapsedMs: number;
  /** Why it stopped early: "cancelled", "folder_limit", "time_limit". */
  partial?: string;
  error?: string;
}

function parseScan(o: Record<string, unknown>): ScanStatus {
  const s = o.state;
  return {
    id: str(o, "id") ?? "",
    path: str(o, "path") ?? "",
    state: s === "done" || s === "cancelled" || s === "failed" ? s : "running",
    dirsScanned: num(o.dirs_scanned),
    files: num(o.files),
    bytes: num(o.bytes),
    skipped: num(o.skipped),
    elapsedMs: num(o.elapsed_ms),
    partial: str(o, "partial"),
    error: str(o, "error"),
  };
}

/** One folder of a disk usage result: totals of everything below it. */
export interface DuDir {
  name: string;
  bytes: number;
  files: number;
  dirs: number;
  skipped: number;
  /** Why it was not read: "system", "too_deep", "unreadable", "not_scanned". */
  note?: string;
  children: DuDir[];
  moreDirs: number;
  moreDirsBytes: number;
  topFiles: { name: string; size: number }[];
  moreFiles: number;
  moreBytes: number;
}

export function parseDuDir(v: unknown, depth = 0): DuDir {
  const o = obj(v);
  return {
    name: str(o, "name") ?? "",
    bytes: num(o.bytes),
    files: num(o.files),
    dirs: num(o.dirs),
    skipped: num(o.skipped),
    note: str(o, "note"),
    // Deep enough for any real tree; a broken answer cannot recurse forever.
    children: depth > 64 || !Array.isArray(o.children) ? [] : o.children.map((c) => parseDuDir(c, depth + 1)),
    moreDirs: num(o.more_dirs),
    moreDirsBytes: num(o.more_dirs_bytes),
    topFiles: (Array.isArray(o.top_files) ? o.top_files : []).map((f) => {
      const fo = obj(f);
      return { name: str(fo, "name") ?? "", size: num(fo.size) };
    }),
    moreFiles: num(o.more_files),
    moreBytes: num(o.more_bytes),
  };
}

export interface DiskUsage extends ScanStatus {
  tree?: DuDir;
}

function parseDiskUsage(v: unknown): DiskUsage {
  const o = obj(v);
  return { ...parseScan(o), ...(o.tree && typeof o.tree === "object" ? { tree: parseDuDir(o.tree) } : {}) };
}

/** Starts sizing the folders of `path` (or joins that walk when it already runs). Another walk on
 *  this PS4: an EngineError with reason "busy". */
export async function startDiskUsage(addr: string, path: string, opts?: RequestOptions): Promise<DiskUsage> {
  return parseDiskUsage(
    await request("/api/ps4/disk-usage", { method: "POST", json: { addr, path }, timeoutMs: 15000, ...opts }),
  );
}

export async function diskUsageStatus(id: string, opts?: RequestOptions): Promise<DiskUsage> {
  return parseDiskUsage(await request(`/api/ps4/disk-usage/${q(id)}`, { timeoutMs: 30000, ...opts }));
}

export async function cancelDiskUsage(id: string, opts?: RequestOptions): Promise<DiskUsage> {
  return parseDiskUsage(await request(`/api/ps4/disk-usage/${q(id)}/cancel`, { method: "POST", ...opts }));
}

// ---------------------------------------------------------------- Cleanup

export type CleanupKind = "package" | "partial" | "empty_folder";

/** A leftover in the PS4's data folder. */
export interface CleanupItem {
  path: string;
  kind: CleanupKind;
  size: number;
  mtime: number;
  /** The game it belongs to, only where that is certain. */
  titleId?: string;
}

export interface CleanupScan extends ScanStatus {
  /** Once the scan is done (or stopped): what it found. */
  items?: CleanupItem[];
  totalBytes?: number;
}

export function parseCleanupItem(v: unknown): CleanupItem | null {
  const o = obj(v);
  const path = str(o, "path");
  const kind = o.kind;
  if (!path || (kind !== "package" && kind !== "partial" && kind !== "empty_folder")) return null;
  const titleId = str(o, "title_id");
  return { path, kind, size: num(o.size), mtime: num(o.mtime), ...(titleId ? { titleId } : {}) };
}

function parseCleanupScan(v: unknown): CleanupScan {
  const o = obj(v);
  const scan: CleanupScan = parseScan(o);
  if (Array.isArray(o.items)) {
    scan.items = o.items.map(parseCleanupItem).filter((i): i is CleanupItem => i !== null);
    scan.totalBytes = num(o.total_bytes);
  }
  return scan;
}

/** Starts looking for leftovers in the PS4's data folder (or joins that scan). Another walk on
 *  this PS4: an EngineError with reason "busy". */
export async function startCleanupScan(addr: string, opts?: RequestOptions): Promise<CleanupScan> {
  return parseCleanupScan(
    await request("/api/ps4/cleanup/scan", { method: "POST", json: { addr }, timeoutMs: 15000, ...opts }),
  );
}

export async function cleanupScanStatus(id: string, opts?: RequestOptions): Promise<CleanupScan> {
  return parseCleanupScan(await request(`/api/ps4/cleanup/scan/${q(id)}`, { timeoutMs: 30000, ...opts }));
}

export async function cancelCleanupScan(id: string, opts?: RequestOptions): Promise<CleanupScan> {
  return parseCleanupScan(await request(`/api/ps4/cleanup/scan/${q(id)}/cancel`, { method: "POST", ...opts }));
}

export interface LeftoversDeleted {
  /** One delete job on the PS4 for each path the cleanup rules allow. */
  jobs: { path: string; job: string }[];
  refused: { path: string; reason: string }[];
}

/** Deletes leftovers: the engine checks each path against the cleanup rules again. */
export async function deleteLeftovers(addr: string, paths: string[], opts?: RequestOptions): Promise<LeftoversDeleted> {
  const json = obj(
    await request("/api/ps4/cleanup/delete", { method: "POST", json: { addr, paths }, timeoutMs: 60000, ...opts }),
  );
  const jobs: LeftoversDeleted["jobs"] = [];
  for (const j of Array.isArray(json.jobs) ? json.jobs : []) {
    const o = obj(j);
    const path = str(o, "path");
    const job = str(o, "job");
    if (path && job) jobs.push({ path, job });
  }
  const refused: LeftoversDeleted["refused"] = [];
  for (const r of Array.isArray(json.refused) ? json.refused : []) {
    const o = obj(r);
    const path = str(o, "path");
    if (path) refused.push({ path, reason: str(o, "reason") ?? "" });
  }
  return { jobs, refused };
}

/** Looks at a job that fail in a row before it counts as lost: one missed answer is no end. */
export const JOB_LOOK_FAILURES = 8;

/** The PS4 no longer lists the job: the helper was restarted, or it ended a while ago. */
export const jobUnknown = () => new EngineError("http", "the PS4 no longer lists this job", undefined, "job_unknown");

/** Waits for a job on the PS4 to end: its final state, or "gone" when the PS4 no longer lists it
 *  (how it ended is not known). */
export async function waitForJob(
  addr: string,
  id: string,
  opts: { pollMs?: number; signal?: AbortSignal; onLook?: (job: Job) => void } = {},
): Promise<Job | "gone"> {
  let failures = 0;
  for (;;) {
    if (opts.signal?.aborted) throw new EngineError("http", "stopped", undefined, "cancelled");
    try {
      const jobs = await listJobs(addr, { quiet: true });
      failures = 0;
      const job = jobs.find((j) => j.id === id);
      if (!job) return "gone";
      opts.onLook?.(job);
      if (job.state === "done" || job.state === "failed" || job.state === "cancelled") return job;
    } catch (e) {
      if (++failures >= JOB_LOOK_FAILURES) throw e;
    }
    await new Promise<void>((r) => setTimeout(r, opts.pollMs ?? 500));
  }
}

/** Whether `path` is on the PS4 no more; throws when the PS4 doesn't say. */
export async function pathGone(addr: string, path: string): Promise<boolean> {
  try {
    await statPath(addr, path, { quiet: true });
    return false;
  } catch (e) {
    if (e instanceof EngineError && e.reason === "not_found") return true;
    throw e;
  }
}

/** Waits for the delete `id` of `path`. A job the PS4 no longer lists counts as done only when
 *  the path is gone. Throws when it did not end well. */
export async function waitForDelete(addr: string, id: string, path: string): Promise<void> {
  const job = await waitForJob(addr, id);
  if (job === "gone") {
    if (!(await pathGone(addr, path))) throw jobUnknown();
  } else if (job.state !== "done") throw new Error(job.error || job.state);
}

/** One package on this computer, read by the engine; with `addr`, compared with that PS4. */
export interface PackageDetails extends LibraryPackage {
  /** It was compared with a PS4. */
  ps4: boolean;
  /** The version of its game on the PS4 ("" when the game isn't there or no PS4 was asked). */
  installedVersion: string;
}

export async function getPackageDetails(
  path: string,
  addr?: string,
  opts?: RequestOptions,
): Promise<PackageDetails> {
  const json = obj(
    await request(`/api/library/package?path=${q(path)}${addr ? `&addr=${q(addr)}` : ""}`, {
      timeoutMs: 60000,
      ...opts,
    }),
  );
  const p = parsePackage({ ...json, path: str(json, "path") ?? path }) as LibraryPackage;
  return { ...p, ps4: json.ps4 === true, installedVersion: str(json, "installed_version") ?? "" };
}

/** One check of one package before an install. */
export interface PreflightCheck {
  /** package, space, firmware, installed, base_game. */
  check: string;
  state: "ok" | "warn" | "unknown";
  /** The facts behind it: need, need_total, free, required, firmware, on_ps4, installed_version. */
  facts: Record<string, unknown>;
}

export interface PreflightItem {
  path: string;
  file: string;
  /** The package, or null when it couldn't be read (`why` says why). */
  pkg: LibraryPackage | null;
  why: string;
  /** "later_part": a later part of a package, which installs with its first part. */
  reason?: string;
  checks: PreflightCheck[];
  /** Every check is ok. */
  ok: boolean;
}

export interface Preflight {
  firmware?: string;
  /** Bytes the PS4's installer can use on its internal storage; null when it couldn't be read. */
  free: number | null;
  /** All the packages together, in bytes. */
  need: number;
  ok: boolean;
  items: PreflightItem[];
}

/** Checks packages on this computer against the PS4 before installing them. Reads only. */
/** Whether the PS4 can download from this computer, asked of the PS4 (a small connection, nothing is
 *  sent). False only when it was tried and did not work: not known is no reason to stop. */
export async function canReachThisComputer(addr: string, opts?: RequestOptions): Promise<boolean> {
  const json = obj(await request(`/api/ps4/install/reach?addr=${encodeURIComponent(addr)}`, { timeoutMs: 30000, ...opts }));
  return json.ok !== false;
}

export async function preflightInstall(
  addr: string,
  paths: string[],
  opts?: RequestOptions,
): Promise<Preflight> {
  const json = obj(
    await request("/api/ps4/install/preflight", {
      method: "POST",
      json: { addr, paths },
      timeoutMs: 60000,
      ...opts,
    }),
  );
  const items: PreflightItem[] = [];
  for (const v of Array.isArray(json.items) ? json.items : []) {
    const o = obj(v);
    const path = str(o, "path");
    if (!path) continue;
    const checks: PreflightCheck[] = [];
    for (const c of Array.isArray(o.checks) ? o.checks : []) {
      const co = obj(c);
      const check = str(co, "check");
      if (!check) continue;
      const facts: Record<string, unknown> = { ...co };
      delete facts.check;
      delete facts.state;
      const state = co.state === "ok" || co.state === "warn" ? co.state : "unknown";
      checks.push({ check, state, facts });
    }
    items.push({
      path,
      file: str(o, "file") ?? path.split(/[\\/]/).pop() ?? path,
      pkg: o.package ? parsePackage(o.package) : null,
      why: str(o, "why") ?? "",
      reason: str(o, "reason"),
      checks,
      ok: o.ok === true,
    });
  }
  return {
    firmware: str(json, "firmware"),
    free: typeof json.free === "number" ? json.free : null,
    need: num(json.need),
    ok: json.ok === true && items.length > 0,
    items,
  };
}

export type RenameState =
  | "rename"
  | "renamed"
  | "same"
  | "exists"
  | "duplicate"
  | "in_use"
  | "unreadable"
  | "failed"
  | "not_allowed";

const RENAME_STATES: readonly RenameState[] = [
  "rename",
  "renamed",
  "same",
  "exists",
  "duplicate",
  "in_use",
  "unreadable",
  "failed",
  "not_allowed",
];

/** One package's new file name, and what happened or would happen. */
export interface RenameItem {
  path: string;
  from: string;
  to: string;
  newPath: string;
  state: RenameState;
  why: string;
}

export interface RenameResult {
  pattern: string;
  apply: boolean;
  renamed: number;
  items: RenameItem[];
}

/** Readable file names for packages on this computer, from `pattern`. Without `apply` nothing
 *  changes: the answer is a preview. The engine never replaces a file that is already there. */
export async function renamePackages(
  paths: string[],
  pattern: string,
  apply: boolean,
  opts?: RequestOptions & { folders?: boolean },
): Promise<RenameResult> {
  const json = obj(
    await request("/api/library/rename", {
      method: "POST",
      json: opts?.folders ? { paths, pattern, apply, folders: true } : { paths, pattern, apply },
      timeoutMs: 180000,
      ...opts,
    }),
  );
  const items: RenameItem[] = [];
  for (const v of Array.isArray(json.items) ? json.items : []) {
    const o = obj(v);
    const path = str(o, "path");
    if (!path) continue;
    items.push({
      path,
      from: str(o, "from") ?? "",
      to: str(o, "to") ?? "",
      newPath: str(o, "new_path") ?? "",
      state: RENAME_STATES.find((s) => s === o.state) ?? "failed",
      why: str(o, "why") ?? "",
    });
  }
  return {
    pattern: str(json, "pattern") ?? pattern,
    apply: json.apply === true,
    renamed: num(json.renamed),
    items,
  };
}

/** The icon inside a package on this computer (PNG); the engine answers 404 when it has none. */
export function packageIconUrl(path: string, baseUrl = ENGINE_URL): string {
  return `${baseUrl}/api/library/package/icon?path=${q(path)}`;
}

// ---------------------------------------------------------------- Making PS4 packages

/** What a package build is asked to make. */
export interface PackageRequest {
  /** The game: a folder with sce_sys/param.sfo, or a PS4 package, on the engine's computer. */
  source: string;
  /** A PS4 update to merge into the game. */
  update?: string;
  /** The source is a whole game whose param.sfo says update (dumped with its update installed). */
  wholeGame?: boolean;
  /** Where the package goes (the source's folder when left out). */
  outputDir?: string;
  /** Where the build writes and reads back before only the result goes to `outputDir` (a fast
   *  drive); left out: everything happens in the output folder. */
  workDir?: string;
  /** The file name without .pkg (the engine's default when left out). */
  name?: string;
  /** Leave these languages' files out (codes as `packageLanguages` lists them). */
  leaveOutLanguages?: string[];
}

export type PackageKind = "game" | "patch" | "addon" | "other";

/** What the update does to the game. */
export interface PackageMerge {
  titleId: string;
  title?: string;
  gameVersion: string;
  updateVersion: string;
  replaced: number;
  added: number;
  /** Trophy files the update carries encrypted: the game's own are kept. */
  keptGameTrophies: string[];
}

/** A game's trophy file that can stop it at start: unreadable (it may be encrypted), the extra
 *  copy a dump adds (the package leaves it out), or a count that doesn't match the trophy sets
 *  the game names. */
export type TrophyWarning =
  | { kind: "unreadable"; path: string }
  | { kind: "extra"; path: string }
  | { kind: "mismatch"; ids: string[]; files: string[] };

/** What a source is, and what a build would make of it. */
export interface PackageInspection {
  source: string;
  update?: string;
  wholeGame: boolean;
  kind: PackageKind;
  title?: string;
  titleId?: string;
  contentId?: string;
  version?: string;
  /** The source is a package (not a folder). */
  package: boolean;
  merge?: PackageMerge;
  files: number;
  bytes: number;
  estimate: number;
  canBuild: boolean;
  why?: string;
  whyCode?: string;
  outputDir: string;
  name: string;
  output: string;
  outputExists: boolean;
  /** Free bytes where it goes (undefined when the system doesn't say). */
  free?: number;
  /** Free bytes in the work folder, when one other than the output folder is used. */
  workFree?: number;
  needed: number;
  room: boolean;
  /** Its files can be written out as a game folder, at `folderOutput`. */
  canFolder: boolean;
  folderOutput: string;
  folderExists: boolean;
  /** A package of its name was written in full but never checked (finish or delete it first). */
  unchecked: boolean;
  /** What the languages left out add up to. */
  leftOutFiles?: number;
  leftOutBytes?: number;
  trophyWarnings: TrophyWarning[];
}

function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
}

function trophyWarnings(v: unknown): TrophyWarning[] {
  const out: TrophyWarning[] = [];
  for (const item of Array.isArray(v) ? v : []) {
    const w = obj(item);
    const path = str(w, "path");
    if (w.kind === "unreadable" && path) out.push({ kind: "unreadable", path });
    else if (w.kind === "extra" && path) out.push({ kind: "extra", path });
    else if (w.kind === "mismatch") out.push({ kind: "mismatch", ids: strings(w.ids), files: strings(w.files) });
  }
  return out;
}

/** A file inside a package (or game folder). */
export interface PackagedFile {
  path: string;
  size: number;
}

/** What a package holds. */
export async function listPackagedFiles(
  source: string,
  opts?: RequestOptions,
): Promise<{ files: PackagedFile[]; count: number; bytes: number; truncated: boolean }> {
  const o = obj(await request("/api/fpkg/files", { method: "POST", json: { source }, timeoutMs: 120000, ...opts }));
  const files: PackagedFile[] = [];
  for (const v of Array.isArray(o.files) ? o.files : []) {
    const f = obj(v);
    const path = str(f, "path");
    if (path) files.push({ path, size: num(f.size) });
  }
  return { files, count: num(o.count), bytes: num(o.bytes), truncated: o.truncated === true };
}

/** One file of a package, to save. */
export function packagedFileUrl(source: string, path: string, baseUrl = ENGINE_URL): string {
  return `${baseUrl}/api/fpkg/file?source=${q(source)}&path=${q(path)}`;
}

function packageBody(r: PackageRequest): Record<string, unknown> {
  return {
    source: r.source,
    ...(r.update ? { update: r.update } : {}),
    ...(r.wholeGame ? { whole_game: true } : {}),
    ...(r.outputDir ? { output_dir: r.outputDir } : {}),
    ...(r.workDir ? { work_dir: r.workDir } : {}),
    ...(r.name ? { name: r.name } : {}),
    ...(r.leaveOutLanguages?.length ? { leave_out_languages: r.leaveOutLanguages } : {}),
  };
}

const PACKAGE_KINDS: readonly PackageKind[] = ["game", "patch", "addon", "other"];

export function parseInspection(v: unknown): PackageInspection {
  const o = obj(v);
  const m = o.merge && typeof o.merge === "object" ? obj(o.merge) : null;
  return {
    source: str(o, "source") ?? "",
    update: str(o, "update"),
    wholeGame: o.whole_game === true,
    kind: PACKAGE_KINDS.find((k) => k === o.kind) ?? "other",
    title: str(o, "title"),
    titleId: str(o, "title_id"),
    contentId: str(o, "content_id"),
    version: str(o, "version"),
    package: o.package === true,
    merge: m
      ? {
          titleId: str(m, "title_id") ?? "",
          title: str(m, "title"),
          gameVersion: str(m, "game_version") ?? "",
          updateVersion: str(m, "update_version") ?? "",
          replaced: num(m.replaced),
          added: num(m.added),
          keptGameTrophies: strings(m.kept_game_trophies),
        }
      : undefined,
    files: num(o.files),
    bytes: num(o.bytes),
    estimate: num(o.estimate),
    canBuild: o.can_build === true,
    why: str(o, "why"),
    whyCode: str(o, "why_code"),
    outputDir: str(o, "output_dir") ?? "",
    name: str(o, "name") ?? "",
    output: str(o, "output") ?? "",
    outputExists: o.output_exists === true,
    free: typeof o.free === "number" ? o.free : undefined,
    workFree: typeof o.work_free === "number" ? o.work_free : undefined,
    needed: num(o.needed),
    room: o.room !== false,
    canFolder: o.can_folder === true,
    folderOutput: str(o, "folder_output") ?? "",
    folderExists: o.folder_exists === true,
    unchecked: o.unchecked === true,
    leftOutFiles: typeof o.left_out_files === "number" ? o.left_out_files : undefined,
    leftOutBytes: typeof o.left_out_bytes === "number" ? o.left_out_bytes : undefined,
    trophyWarnings: trophyWarnings(o.trophy_warnings),
  };
}

/** What `r` would make; nothing is written. A source that isn't a PS4 game or package: an
 *  EngineError with its reason (not_a_game, not_a_package, not_an_update, ...). */
export async function inspectPackage(r: PackageRequest, opts?: RequestOptions): Promise<PackageInspection> {
  return parseInspection(
    await request("/api/fpkg/inspect", { method: "POST", json: packageBody(r), timeoutMs: 120000, ...opts }),
  );
}

export type BuildState = "running" | "done" | "failed" | "cancelled";
/** `move`: the result is copied from the work folder to the output folder (another drive). */
export type BuildStage = "write" | "hash" | "verify" | "move";

/** A package build as the engine reports it. */
export interface PackageBuild {
  id: string;
  /** A package, or a game folder. */
  make: "pkg" | "folder";
  state: BuildState;
  stage: BuildStage;
  /** 0 to 1 over writing, hashing and reading back. */
  progress: number;
  /** The game's files' bytes. */
  bytes: number;
  source: string;
  update?: string;
  output: string;
  title?: string;
  contentId?: string;
  version?: string;
  startedMs: number;
  elapsedMs: number;
  /** The finished package's size. */
  size?: number;
  error?: string;
  /** The saved server a game folder is written to (`output` is a path on it). */
  server?: string;
  /** Made in a work folder on another drive: the result is copied to `output`. */
  moves?: boolean;
  /** Stopped while it was read back: the whole package, still to be checked. */
  unchecked?: { path: string; bytes: number };
}

export function parseBuild(v: unknown): PackageBuild {
  const o = obj(v);
  const s = o.state;
  const st = o.stage;
  return {
    id: str(o, "id") ?? "",
    make: o.make === "folder" ? "folder" : "pkg",
    state: s === "done" || s === "failed" || s === "cancelled" ? s : "running",
    stage: st === "hash" || st === "verify" || st === "move" ? st : "write",
    progress: Math.min(1, Math.max(0, num(o.progress))),
    bytes: num(o.bytes),
    source: str(o, "source") ?? "",
    update: str(o, "update"),
    output: str(o, "output") ?? "",
    title: str(o, "title"),
    contentId: str(o, "content_id"),
    version: str(o, "version"),
    startedMs: num(o.started_ms),
    elapsedMs: num(o.elapsed_ms),
    size: typeof o.size === "number" ? o.size : undefined,
    error: str(o, "error"),
    server: str(o, "server"),
    ...(o.moves === true ? { moves: true } : {}),
    unchecked: parseUnchecked(o.unchecked),
  };
}

function parseUnchecked(v: unknown): { path: string; bytes: number } | undefined {
  if (!v || typeof v !== "object") return undefined;
  const u = obj(v);
  const path = str(u, "path");
  return path ? { path, bytes: num(u.bytes) } : undefined;
}

/** Starts making the package in the background. Refused before anything is written: too little
 *  room (reason no_space), a file of that name (exists), another build (busy), or a source no
 *  package can be made of (its why_code). */
export async function startPackageBuild(
  r: PackageRequest & {
    keepBoth?: boolean;
    gentle?: boolean;
    make?: "pkg" | "folder";
    /** A game folder written straight to a folder on a saved server. */
    toServer?: { sourceId: string; dir: string };
  },
  opts?: RequestOptions,
): Promise<PackageBuild> {
  const json = {
    ...packageBody(r),
    ...(r.keepBoth ? { keep_both: true } : {}),
    ...(r.gentle ? { gentle: true } : {}),
    ...(r.make === "folder" ? { make: "folder" } : {}),
    ...(r.make === "folder" && r.toServer
      ? { destination: { kind: "server", source_id: r.toServer.sourceId, dir: r.toServer.dir } }
      : {}),
  };
  return parseBuild(await request("/api/fpkg/build", { method: "POST", json, timeoutMs: 120000, ...opts }));
}

export async function packageBuildStatus(id: string, opts?: RequestOptions): Promise<PackageBuild> {
  return parseBuild(await request(`/api/fpkg/builds/${q(id)}`, opts));
}

export async function listPackageBuilds(opts?: RequestOptions): Promise<PackageBuild[]> {
  const o = obj(await request("/api/fpkg/builds", opts));
  return (Array.isArray(o.builds) ? o.builds : []).map(parseBuild).filter((b) => b.id);
}

export async function cancelPackageBuild(id: string, opts?: RequestOptions): Promise<PackageBuild> {
  return parseBuild(await request(`/api/fpkg/builds/${q(id)}/cancel`, { method: "POST", ...opts }));
}

/** One language a game's file and folder names name. */
export interface LanguageGroup {
  /** As a build's leaveOutLanguages names it: fr, pt-BR, zh-Hans, … */
  code: string;
  /** Its English name. */
  name: string;
  files: number;
  bytes: number;
  /** A few of its paths, the largest first. */
  examples: string[];
}

export function parseLanguages(v: unknown): LanguageGroup[] {
  const o = obj(v);
  return (Array.isArray(o.languages) ? o.languages : [])
    .map((x) => {
      const g = obj(x);
      return {
        code: str(g, "code") ?? "",
        name: str(g, "name") ?? "",
        files: num(g.files),
        bytes: num(g.bytes),
        examples: (Array.isArray(g.examples) ? g.examples : []).filter((e): e is string => typeof e === "string"),
      };
    })
    .filter((g) => g.code);
}

/** The languages a game's file and folder names name, the largest first. Only names are read. */
export async function packageLanguages(r: PackageRequest, opts?: RequestOptions): Promise<LanguageGroup[]> {
  const json = packageBody({ ...r, leaveOutLanguages: undefined });
  return parseLanguages(await request("/api/fpkg/languages", { method: "POST", json, timeoutMs: 120000, ...opts }));
}

/** A package a build wrote in full and never checked (it stopped while it was read back). */
export interface UncheckedPackage {
  /** `<name>.pkg.partial`. */
  path: string;
  bytes: number;
  /** The name it gets once checked. */
  output: string;
  title?: string;
  version?: string;
}

/** The unchecked packages in a folder on the engine's computer; with `workDir`, also those builds
 *  into that folder left in the work folder. */
export async function listUncheckedPackages(dir: string, opts?: RequestOptions, workDir?: string): Promise<UncheckedPackage[]> {
  const work = workDir?.trim() ? `&work_dir=${q(workDir.trim())}` : "";
  const o = obj(await request(`/api/fpkg/unchecked?dir=${q(dir)}${work}`, opts));
  return (Array.isArray(o.packages) ? o.packages : [])
    .map((v) => {
      const p = obj(v);
      return {
        path: str(p, "path") ?? "",
        bytes: num(p.bytes),
        output: str(p, "output") ?? "",
        title: str(p, "title"),
        version: str(p, "version"),
      };
    })
    .filter((p) => p.path);
}

/** Checks an unchecked package and names it; followed as a build. */
export async function finishUncheckedPackage(path: string, opts?: RequestOptions): Promise<PackageBuild> {
  return parseBuild(await request("/api/fpkg/unchecked/finish", { method: "POST", json: { path }, ...opts }));
}

/** Removes an unchecked package. */
export async function deleteUncheckedPackage(path: string, opts?: RequestOptions): Promise<void> {
  await request("/api/fpkg/unchecked/delete", { method: "POST", json: { path }, ...opts });
}

// ─── Network sources: NAS and servers (SMB, FTP, FTPS, SFTP, WebDAV), and cloud drives ───────────

/** The cloud drives, all read only. */
export type CloudProtocol = "gdrive" | "onedrive" | "baidu" | "dropbox";

export type ServerProtocol = "smb" | "ftp" | "ftps" | "sftp" | "webdav" | "webdavs" | "nfs";

export type SourceProtocol = ServerProtocol | CloudProtocol;

export const SOURCE_PROTOCOLS: readonly ServerProtocol[] = ["smb", "ftp", "ftps", "sftp", "webdav", "webdavs", "nfs"];

const CLOUD_PROTOCOLS: readonly CloudProtocol[] = ["gdrive", "onedrive", "baidu", "dropbox"];

/** What the person brings from a service's console: nothing, an ID, or an ID and a secret. */
export type CloudKey = "none" | "id" | "id_and_secret";

/** One cloud drive this engine knows. */
export interface CloudService {
  id: CloudProtocol;
  /** false: not offered in this version. */
  available: boolean;
  key: CloudKey;
  /** Baidu: only the app's own folder can be opened, so the app's name goes in `share`. */
  appFolder: boolean;
}

/** A cloud drive's sign-in, as the list has it. */
export interface CloudState {
  /** none: never signed in, or signed out here; again: it expired or was withdrawn. */
  signIn: "none" | "ok" | "again";
  /** Whom it is signed in as ("" when the service did not say). */
  account: string;
}

/** A cloud drive's sign-in under way. */
export type SignIn =
  | { status: "none" }
  | {
      status: "waiting";
      /** paste: the page shows a code to paste here; else what is pasted is the page's address. */
      kind: string;
      /** The page to open. */
      url: string;
      /** What to type there ("" for none). */
      userCode: string;
      /** What a QR code should hold ("" for none). */
      qr: string;
      /** Whether something may be pasted ({@link finishCloudSignIn}). */
      paste: boolean;
    }
  | { status: "done"; account: string }
  | {
      status: "denied" | "expired" | "failed";
      reason: string;
      error: string;
      hint: string;
      /** The app's own words, where the engine was not what refused. */
      key?: string;
    };

/** A saved source as the engine lists it (never its password). */
export interface Source {
  id: string;
  name: string;
  protocol: SourceProtocol;
  host: string;
  port: number;
  /** SMB: the share. */
  share: string;
  user: string;
  startPath: string;
  /** SFTP/FTP: paths from the server's own `/`. */
  fromRoot: boolean;
  /** The server key the user accepted ("SHA256:..."), if any. */
  hostKey: string;
  /** WebDAV over HTTPS: a self-signed certificate is accepted. */
  insecureTls: boolean;
  /** Games may rename package files here (off unless turned on). */
  allowRename: boolean;
  hasSecret: boolean;
  /** Cloud drives only. There `user` is the client ID, `share` Baidu's app name, `host` empty. */
  cloud?: CloudState;
}

/** What the add/edit form sends. A password left empty keeps the saved one (editing). */
export interface SourceForm {
  name: string;
  protocol: SourceProtocol;
  host: string;
  port?: number;
  share?: string;
  user?: string;
  startPath?: string;
  fromRoot?: boolean;
  insecureTls?: boolean;
  allowRename?: boolean;
  password?: string;
  keyPem?: string;
  keyPassphrase?: string;
  /** Cloud drives whose key has two parts. Left empty on an edit, the saved one stays. */
  clientSecret?: string;
  /** A source not saved yet: the server key the person trusted for it ("SHA256:..."). */
  hostKey?: string;
}

export function parseSource(v: unknown): Source | null {
  const o = obj(v);
  const id = str(o, "id");
  const cloudDrive = CLOUD_PROTOCOLS.find((p) => p === o.protocol);
  const protocol = cloudDrive ?? SOURCE_PROTOCOLS.find((p) => p === o.protocol);
  if (!id || !protocol) return null;
  const cloud = obj(o.cloud);
  return {
    id,
    name: str(o, "name") ?? id,
    protocol,
    host: str(o, "host") ?? "",
    port: num(o.port),
    share: str(o, "share") ?? "",
    user: str(o, "user") ?? "",
    startPath: str(o, "start_path") ?? "",
    fromRoot: o.from_root === true,
    hostKey: str(o, "host_key") ?? "",
    insecureTls: o.insecure_tls === true,
    allowRename: o.allow_rename === true,
    hasSecret: o.has_secret === true,
    ...(cloudDrive
      ? {
          cloud: {
            signIn: cloud.sign_in === "ok" || cloud.sign_in === "again" ? cloud.sign_in : "none",
            account: str(cloud, "account") ?? "",
          },
        }
      : {}),
  };
}

function sourceBody(form: SourceForm, id?: string): unknown {
  return {
    id,
    source: {
      name: form.name,
      protocol: form.protocol,
      host: form.host,
      port: form.port || undefined,
      share: form.share ?? "",
      user: form.user ?? "",
      start_path: form.startPath ?? "",
      from_root: form.fromRoot ?? false,
      insecure_tls: form.insecureTls ?? false,
      allow_rename: form.allowRename ?? false,
    },
    password: form.password || undefined,
    key_pem: form.keyPem || undefined,
    key_passphrase: form.keyPassphrase || undefined,
    client_secret: form.clientSecret?.trim() || undefined,
    host_key: form.hostKey || undefined,
  };
}

/** The cloud drives this engine offers. */
export async function listCloudServices(opts?: RequestOptions): Promise<CloudService[]> {
  const json = obj(await request("/api/sources/cloud", opts));
  const out: CloudService[] = [];
  for (const item of Array.isArray(json.services) ? json.services : []) {
    const o = obj(item);
    const id = CLOUD_PROTOCOLS.find((p) => p === o.id);
    if (!id) continue;
    out.push({
      id,
      available: o.available === true,
      key: o.key === "id" || o.key === "id_and_secret" ? o.key : "none",
      appFolder: o.app_folder === true,
    });
  }
  return out;
}

export function parseSignIn(v: unknown): SignIn {
  const o = obj(v);
  switch (o.status) {
    case "waiting":
      return {
        status: "waiting",
        kind: str(o, "kind") ?? "",
        url: str(o, "url") ?? "",
        userCode: str(o, "user_code") ?? "",
        qr: str(o, "qr") ?? "",
        paste: o.paste === true,
      };
    case "done":
      return { status: "done", account: str(o, "account") ?? "" };
    case "denied":
    case "expired":
    case "failed":
      return { status: o.status, reason: str(o, "reason") ?? "", error: str(o, "error") ?? "", hint: str(o, "hint") ?? "" };
    default:
      return { status: "none" };
  }
}

/** Starts signing in to a saved cloud drive, in the place of a sign-in under way. The texts are what
 *  the browser's tab says at the end. */
export async function startCloudSignIn(id: string, doneText: string, failedText: string, opts?: RequestOptions): Promise<SignIn> {
  return parseSignIn(
    await request(`/api/sources/${q(id)}/sign-in`, {
      method: "POST",
      json: { done_text: doneText, failed_text: failedText },
      timeoutMs: 60000,
      ...opts,
    }),
  );
}

export async function cloudSignInStatus(id: string, opts?: RequestOptions): Promise<SignIn> {
  return parseSignIn(await request(`/api/sources/${q(id)}/sign-in`, opts));
}

export async function cancelCloudSignIn(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/sources/${q(id)}/sign-in`, { method: "DELETE", ...opts });
}

/** The address the browser stopped at, pasted. */
export async function finishCloudSignIn(id: string, pasted: string, opts?: RequestOptions): Promise<SignIn> {
  return parseSignIn(
    await request(`/api/sources/${q(id)}/sign-in/finish`, { method: "POST", json: { pasted }, timeoutMs: 90000, ...opts }),
  );
}

export async function signOutOfCloud(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/sources/${q(id)}/sign-out`, { method: "POST", ...opts });
}

export async function listSources(opts?: RequestOptions): Promise<Source[]> {
  const json = obj(await request("/api/sources", opts));
  const out: Source[] = [];
  for (const item of Array.isArray(json.sources) ? json.sources : []) {
    const s = parseSource(item);
    if (s) out.push(s);
  }
  return out;
}

export async function addSource(form: SourceForm, opts?: RequestOptions): Promise<Source> {
  const s = parseSource(
    await request("/api/sources", { method: "POST", json: sourceBody(form), timeoutMs: 30000, ...opts }),
  );
  if (!s) throw new EngineError("bad_response", "/api/sources: no source");
  return s;
}

export async function updateSource(id: string, form: SourceForm, opts?: RequestOptions): Promise<Source> {
  const route = `/api/sources/${q(id)}`;
  const s = parseSource(await request(route, { method: "PUT", json: sourceBody(form), timeoutMs: 30000, ...opts }));
  if (!s) throw new EngineError("bad_response", `${route}: no source`);
  return s;
}

export async function deleteSource(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/sources/${q(id)}`, { method: "DELETE", ...opts });
}

/** How trying a source went: `hostKey` is a server key to accept before it can be used. */
export interface SourceTest {
  ok: boolean;
  error: string;
  reason: string;
  hint: string;
  hostKey: string;
}

function parseSourceTest(v: unknown): SourceTest {
  const o = obj(v);
  return {
    ok: o.ok === true,
    error: str(o, "error") ?? "",
    reason: str(o, "reason") ?? "",
    hint: str(o, "hint") ?? "",
    hostKey: str(o, "host_key") ?? "",
  };
}

export async function testSource(id: string, opts?: RequestOptions): Promise<SourceTest> {
  return parseSourceTest(
    await request(`/api/sources/${q(id)}/test`, { method: "POST", timeoutMs: 45000, ...opts }),
  );
}

/** Tries a source before it is saved (`id` when editing one: its saved password is used). */
export async function testSourceForm(form: SourceForm, id?: string, opts?: RequestOptions): Promise<SourceTest> {
  return parseSourceTest(
    await request("/api/sources/test", { method: "POST", json: sourceBody(form, id), timeoutMs: 45000, ...opts }),
  );
}

export async function acceptSourceKey(id: string, fingerprint: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/sources/${q(id)}/host-key`, {
    method: "POST",
    json: { fingerprint },
    timeoutMs: 30000,
    ...opts,
  });
}

/** The shares an SMB server offers (for the form's share field). */
export async function listSourceShares(form: SourceForm, id?: string, opts?: RequestOptions): Promise<string[]> {
  const json = obj(
    await request("/api/sources/shares", { method: "POST", json: sourceBody(form, id), timeoutMs: 30000, ...opts }),
  );
  const out: string[] = [];
  for (const item of Array.isArray(json.shares) ? json.shares : []) {
    const name = str(obj(item), "name");
    if (name) out.push(name);
  }
  return out;
}

export interface SourceEntry {
  name: string;
  isDir: boolean;
  size: number;
  mtime: number;
}

export interface SourcePage {
  entries: SourceEntry[];
  nextCursor: string;
}

/** `remote://<id>/<path>`: how a file on a saved source travels through the app. A name's `%` and
 *  `\` are escaped, as the engine reads them. */
export function sourcePath(id: string, path: string): string {
  const segs = path
    .split("/")
    .filter((s) => s !== "")
    .map((s) => s.replace(/%/g, "%25").replace(/\\/g, "%5C"));
  return `remote://${id}/${segs.join("/")}`;
}

/** A `remote://` path's source id and the folder path on it (names unescaped), or null. */
export function parseSourcePath(remote: string): { id: string; path: string } | null {
  const m = /^remote:\/\/([A-Za-z0-9_-]{1,64})(\/.*)?$/.exec(remote.trim());
  if (!m) return null;
  const path = (m[2] ?? "/")
    .split("/")
    .filter((s) => s !== "")
    .map((s) => {
      try {
        return decodeURIComponent(s);
      } catch {
        return s;
      }
    })
    .join("/");
  return { id: m[1], path: `/${path}` };
}

export function isSourcePath(path: string): boolean {
  return path.trim().startsWith("remote://");
}

/** `refresh`: a cloud drive's list is kept for some minutes (Baidu allows few requests); this asks anew. */
export async function browseSource(path: string, cursor?: string, opts?: RequestOptions & { refresh?: boolean }): Promise<SourcePage> {
  const { refresh, ...rest } = opts ?? {};
  const json = obj(
    await request("/api/sources/browse", {
      method: "POST",
      json: { path, cursor: cursor || undefined, refresh: refresh || undefined },
      timeoutMs: 60000,
      ...rest,
    }),
  );
  const entries: SourceEntry[] = [];
  for (const item of Array.isArray(json.entries) ? json.entries : []) {
    const o = obj(item);
    const name = str(o, "name");
    if (!name) continue;
    entries.push({ name, isDir: o.is_dir === true, size: num(o.size), mtime: num(o.mtime) });
  }
  return { entries, nextCursor: str(json, "next_cursor") ?? "" };
}

// ─── Cheat repositories: GoldHEN cheat files from the community repositories ─────────────────────

export interface CheatRepo {
  id: string;
  name: string;
  url: string;
}

export interface CheatRepoEntry {
  filename: string;
  gameTitle: string;
  format: string;
  repoId: string;
  titleId: string;
  gameVersion: string;
  /** Made for the version installed on the PS4 (only in `availableCheats`). */
  matches: boolean;
}

export interface CheatsForGame {
  titleId: string;
  name: string;
  version: string;
  entries: CheatRepoEntry[];
}

function parseRepoEntry(v: unknown): CheatRepoEntry | null {
  const o = obj(v);
  const filename = str(o, "filename");
  if (!filename) return null;
  return {
    filename,
    gameTitle: str(o, "game_title") ?? "",
    format: str(o, "format") ?? "json",
    repoId: str(o, "repo_id") ?? "",
    titleId: str(o, "title_id") ?? "",
    gameVersion: str(o, "game_version") ?? "",
    matches: o.matches === true,
  };
}

function repoEntries(v: unknown): CheatRepoEntry[] {
  const out: CheatRepoEntry[] = [];
  for (const item of Array.isArray(v) ? v : []) {
    const e = parseRepoEntry(item);
    if (e) out.push(e);
  }
  return out;
}

export async function listCheatRepos(opts?: RequestOptions): Promise<CheatRepo[]> {
  const json = obj(await request("/api/cheats/repos", opts));
  const out: CheatRepo[] = [];
  for (const item of Array.isArray(json.repos) ? json.repos : []) {
    const o = obj(item);
    const id = str(o, "id");
    if (id) out.push({ id, name: str(o, "name") ?? id, url: str(o, "url") ?? "" });
  }
  return out;
}

/** Cheat files whose name or game matches `q`; `failed` names repositories that could not be read. */
export async function searchCheatRepos(
  q: string,
  opts?: RequestOptions,
): Promise<{ entries: CheatRepoEntry[]; truncated: boolean; failed: string[] }> {
  const json = obj(await request(`/api/cheats/repos/search?q=${q_(q)}`, { timeoutMs: 60000, ...opts }));
  return {
    entries: repoEntries(json.entries),
    truncated: json.truncated === true,
    failed: Array.isArray(json.failed) ? json.failed.filter((x): x is string => typeof x === "string") : [],
  };
}

/** For each game installed on the PS4, the cheat files the repositories have for it. */
export async function availableCheats(
  addr: string,
  opts?: RequestOptions,
): Promise<{ games: CheatsForGame[]; failed: string[] }> {
  const json = obj(await request(`/api/ps4/cheats/available?addr=${q_(addr)}`, { timeoutMs: 60000, ...opts }));
  const games: CheatsForGame[] = [];
  for (const item of Array.isArray(json.games) ? json.games : []) {
    const o = obj(item);
    const titleId = str(o, "title_id");
    if (!titleId) continue;
    games.push({ titleId, name: str(o, "name") ?? titleId, version: str(o, "version") ?? "", entries: repoEntries(o.entries) });
  }
  return {
    games,
    failed: Array.isArray(json.failed) ? json.failed.filter((x): x is string => typeof x === "string") : [],
  };
}

/** Downloads a repository's cheat file and queues its upload to GoldHEN's folder (as `addCheatFile`). */
export async function downloadCheat(
  addr: string,
  repoId: string,
  filename: string,
  opts?: RequestOptions,
): Promise<CheatAdded> {
  const json = obj(
    await request("/api/ps4/cheats/download", {
      method: "POST",
      json: { addr, repo_id: repoId, filename },
      timeoutMs: 60000,
      ...opts,
    }),
  );
  const id = str(json, "id");
  if (!id) throw new EngineError("bad_response", "/api/ps4/cheats/download: no id");
  return {
    id,
    dest: str(json, "dest") ?? "",
    titleId: str(json, "title_id") ?? "",
    version: str(json, "version"),
    format: str(json, "format") ?? "",
  };
}

const q_ = encodeURIComponent;

// ─── Payload catalog, sources, updates and rollback ──────────────────────────────────────────────

/** A known PS4 payload: its project and where its releases are (a link, nothing downloaded). */
export interface CatalogPayload {
  id: string;
  name: string;
  /** English line from the engine (the app shows its own translation by id). */
  role: string;
  homepage: string;
  releasesUrl: string;
  /** "" = no file to send (the project page only). */
  assetHint: string;
}

export interface PayloadVersion {
  tag: string;
  file: string;
  /** On this computer: what the send takes. */
  path: string;
  size: number;
  downloadedAt: number;
  /** The file's SHA-256 ("" for a copy kept by an older engine). */
  sha256: string;
}

/** A release of a payload's project. */
export interface PayloadRelease {
  tag: string;
  prerelease: boolean;
  publishedAt: string;
  /** The files a download may take, the usual one first. */
  files: { name: string; size: number }[];
}

export interface PayloadSource {
  id: string;
  name: string;
  host: string;
  owner: string;
  repo: string;
  assetHint: string;
  releasesUrl: string;
  current: PayloadVersion | null;
  /** Kept downloads, newest first. */
  versions: PayloadVersion[];
}

export interface PayloadUpdate {
  id: string;
  name: string;
  current: string;
  latest: string | null;
  newer: boolean;
  error: string;
}

function parseVersion(v: unknown): PayloadVersion | null {
  const o = obj(v);
  const tag = str(o, "tag");
  const path = str(o, "path");
  if (!tag || !path) return null;
  return { tag, path, file: str(o, "file") ?? "", size: num(o.size), downloadedAt: num(o.downloaded_at), sha256: str(o, "sha256") ?? "" };
}

export function parsePayloadSource(v: unknown): PayloadSource | null {
  const o = obj(v);
  const id = str(o, "id");
  if (!id) return null;
  const versions: PayloadVersion[] = [];
  for (const x of Array.isArray(o.versions) ? o.versions : []) {
    const pv = parseVersion(x);
    if (pv) versions.push(pv);
  }
  return {
    id,
    name: str(o, "name") ?? id,
    host: str(o, "host") ?? "",
    owner: str(o, "owner") ?? "",
    repo: str(o, "repo") ?? "",
    assetHint: str(o, "asset_hint") ?? "",
    releasesUrl: str(o, "releases_url") ?? "",
    current: parseVersion(o.current),
    versions,
  };
}

function oneSource(route: string, v: unknown): PayloadSource {
  const s = parsePayloadSource(v);
  if (!s) throw new EngineError("bad_response", `${route}: no source`);
  return s;
}

export async function payloadCatalog(opts?: RequestOptions): Promise<CatalogPayload[]> {
  const json = obj(await request("/api/payloads/catalog", opts));
  const out: CatalogPayload[] = [];
  for (const item of Array.isArray(json.payloads) ? json.payloads : []) {
    const o = obj(item);
    const id = str(o, "id");
    if (!id) continue;
    out.push({
      id,
      name: str(o, "name") ?? id,
      role: str(o, "role") ?? "",
      homepage: str(o, "homepage") ?? "",
      releasesUrl: str(o, "releases_url") ?? "",
      assetHint: str(o, "asset_hint") ?? "",
    });
  }
  return out;
}

export async function listPayloadSources(opts?: RequestOptions): Promise<PayloadSource[]> {
  const json = obj(await request("/api/payloads/sources", opts));
  const out: PayloadSource[] = [];
  for (const item of Array.isArray(json.sources) ? json.sources : []) {
    const s = parsePayloadSource(item);
    if (s) out.push(s);
  }
  return out;
}

/** Adds a catalog entry (`catalogId`) or a repository page (`url`) as a payload source. */
export async function addPayloadSource(
  add: { catalogId: string } | { url: string; name?: string; assetHint?: string },
  opts?: RequestOptions,
): Promise<PayloadSource> {
  const route = "/api/payloads/sources";
  const json =
    "catalogId" in add
      ? { catalog_id: add.catalogId }
      : { url: add.url, name: add.name || undefined, asset_hint: add.assetHint || undefined };
  return oneSource(route, await request(route, { method: "POST", json, timeoutMs: 30000, ...opts }));
}

export async function removePayloadSource(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/payloads/sources/${q(id)}`, { method: "DELETE", ...opts });
}

/** The releases of a source's or a catalog payload's project that have a file to send, newest
 *  first. The engine keeps the list an hour. */
export async function payloadReleases(id: string, opts?: RequestOptions): Promise<PayloadRelease[]> {
  const json = obj(await request(`/api/payloads/sources/${q(id)}/releases`, { timeoutMs: 70000, ...opts }));
  const out: PayloadRelease[] = [];
  for (const item of Array.isArray(json.releases) ? json.releases : []) {
    const o = obj(item);
    const tag = str(o, "tag");
    const files = (Array.isArray(o.files) ? o.files : [])
      .map((f) => ({ name: str(obj(f), "name") ?? "", size: num(obj(f).size) }))
      .filter((f) => f.name);
    if (tag && files.length > 0)
      out.push({ tag, prerelease: o.prerelease === true, publishedAt: str(o, "published_at") ?? "", files });
  }
  return out;
}

/** Downloads the newest release's file (or `tag`'s, or its `file`): it becomes the current
 *  version. `id`: a source's, or a catalog payload's. */
export async function downloadPayload(
  id: string,
  tag?: string,
  file?: string,
  opts?: RequestOptions,
): Promise<PayloadSource> {
  const route = `/api/payloads/sources/${q(id)}/download`;
  return oneSource(route, await request(route, { method: "POST", json: { tag, file }, timeoutMs: 180000, ...opts }));
}

/** PS4Upload's own build of the ELF loader (lib/loaderStart `own`): its file on the engine's
 *  computer. */
export async function ownElfLoader(opts?: RequestOptions): Promise<string> {
  const json = obj(await request("/api/payloads/elf-loader", { method: "POST", ...opts }));
  if (typeof json.path !== "string" || !json.path) throw new EngineError("bad_response", "the ELF loader has no file");
  return json.path;
}

/** Makes the kept copy before the current one (or `tag`) current again. */
export async function rollbackPayload(id: string, tag?: string, opts?: RequestOptions): Promise<PayloadSource> {
  const route = `/api/payloads/sources/${q(id)}/rollback`;
  return oneSource(route, await request(route, { method: "POST", json: { tag }, ...opts }));
}

function parseUpdates(v: unknown): { checkedAt: number | null; updates: PayloadUpdate[] } {
  const o = obj(v);
  const updates: PayloadUpdate[] = [];
  for (const item of Array.isArray(o.updates) ? o.updates : []) {
    const u = obj(item);
    const id = str(u, "id");
    if (!id) continue;
    updates.push({
      id,
      name: str(u, "name") ?? id,
      current: str(u, "current") ?? "",
      latest: str(u, "latest") ?? null,
      newer: u.newer === true,
      error: str(u, "error") ?? "",
    });
  }
  return { checkedAt: typeof o.checked_at === "number" ? o.checked_at : null, updates };
}

export async function payloadUpdates(opts?: RequestOptions): Promise<{ checkedAt: number | null; updates: PayloadUpdate[] }> {
  return parseUpdates(await request("/api/payloads/updates", opts));
}

/** Looks for newer releases; `kept`: from what was read in the last hour. */
export async function checkPayloadUpdates(
  kept = false,
  opts?: RequestOptions,
): Promise<{ checkedAt: number | null; updates: PayloadUpdate[] }> {
  return parseUpdates(await request(`/api/payloads/updates/check${kept ? "?kept=true" : ""}`, { method: "POST", timeoutMs: 120000, ...opts }));
}

// ---------------------------------------------------------------- Upload controls

/** Pause an upload: a waiting one is skipped, a running one stops and keeps what reached the PS4. */
export async function pauseTransfer(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/transfers/${q(id)}/pause`, { method: "POST", ...opts });
}

/** A paused upload goes back in line and picks up from what the PS4 holds. */
export async function resumeTransfer(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/transfers/${q(id)}/resume`, { method: "POST", ...opts });
}

/** Run a waiting or paused upload next; the one running pauses for it and goes on afterwards. */
export async function sendTransferNow(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/transfers/${q(id)}/send-now`, { method: "POST", ...opts });
}

/** The upload switches the engine keeps (Settings › Uploads › Behavior). */
export interface TransferOptions {
  /** An upload whose PS4 stopped answering goes on by itself once it is back. */
  autoResume: boolean;
  /** The PS4 reads large files back from its drive to check them. */
  verifyWrites: boolean;
  /** What is added starts in its turn; off: added paused, for Start queue. */
  startOnAdd: boolean;
}

export interface TransferSettings extends TransferOptions {
  /** MB/s for each upload; null for no limit. */
  bandwidthCapMbps: number | null;
  /** A PS4 in rest mode is woken when an upload waits for it. */
  wakeForUploads: boolean;
}

function parseTransferSettings(v: unknown): TransferSettings {
  const o = obj(v);
  const n = o.bandwidth_cap_mbps;
  return {
    bandwidthCapMbps: typeof n === "number" && n > 0 ? n : null,
    wakeForUploads: o.wake_for_uploads !== false,
    autoResume: o.auto_resume !== false,
    verifyWrites: o.verify_writes !== false,
    startOnAdd: o.start_on_add !== false,
  };
}

/** Changes the engine's upload switches; the ones left out stay as they are. */
export async function setTransferOptions(patch: Partial<TransferOptions>, opts?: RequestOptions): Promise<TransferSettings> {
  const json: Record<string, boolean> = {};
  if (patch.autoResume !== undefined) json.auto_resume = patch.autoResume;
  if (patch.verifyWrites !== undefined) json.verify_writes = patch.verifyWrites;
  if (patch.startOnAdd !== undefined) json.start_on_add = patch.startOnAdd;
  return parseTransferSettings(await request("/api/transfers/settings", { method: "POST", json, ...opts }));
}

/** `addr`: whether that PS4 is woken (each has its own choice). */
export async function getTransferSettings(opts?: RequestOptions, addr?: string): Promise<TransferSettings> {
  return parseTransferSettings(await request(`/api/transfers/settings${addr ? `?addr=${q(addr)}` : ""}`, opts));
}

/** The speed limit (MB/s, null or 0 for none): uploads that start or resume from now on use it. */
export async function setTransferSettings(
  bandwidthCapMbps: number | null,
  opts?: RequestOptions,
): Promise<TransferSettings> {
  return parseTransferSettings(
    await request("/api/transfers/settings", {
      method: "POST",
      json: { bandwidth_cap_mbps: bandwidthCapMbps ?? 0 },
      ...opts,
    }),
  );
}

/** Wake this PS4 when it is in rest mode and an upload waits for it, or not. */
export async function setWakeForUploads(on: boolean, addr: string, opts?: RequestOptions): Promise<TransferSettings> {
  return parseTransferSettings(
    await request("/api/transfers/settings", { method: "POST", json: { wake_for_uploads: on, addr }, ...opts }),
  );
}

// ---------------------------------------------------------------- The engine's queue

export type QueueKind = "upload" | "archive" | "install";
export type QueueStatus = "queued" | "running" | "paused" | "done" | "failed" | "cancelled" | "interrupted";

const QUEUE_STATUSES: readonly string[] = ["queued", "running", "paused", "done", "failed", "cancelled", "interrupted"];

/** One item of the engine's queue (an upload or an install), as every app using the engine sees it. */
export interface QueueItem {
  id: string;
  /** The PS4's host, lower case: what groups the line. */
  console: string;
  addr: string;
  kind: QueueKind;
  label: string;
  status: QueueStatus;
  /** upload: `src`, `dest`; install: `src` (on this computer) or `path` (on the PS4). */
  request: Record<string, unknown>;
  /** uploading, uninstalling, starting, installing. */
  phase?: string;
  /** The upload's transfer id, or the install's task on the PS4. */
  job?: string;
  runs: number;
  error?: string;
  /** Why it ended: already_installed, install_failed, install_lost, uninstall_failed, a reason token. */
  code?: string;
  /** The PS4's own code for an install it refused or stopped. */
  ps4Code?: string;
  titleId?: string;
  /** An install that uninstalls this title first (asked with Uninstall and install again). */
  uninstallFirst?: string;
  /** An install's start answer: content_id, title_id, type, size, patch. */
  info: Record<string, unknown>;
  /** The latest figures: an upload's bytes, an install's transferred/length/rest_sec/preparing. */
  progress: Record<string, unknown>;
  /** A waiting item's place in its PS4's line, from 0. */
  position?: number;
}

export interface QueueConsole {
  console: string;
  state: "idle" | "waiting" | "running";
  waitingFor?: "other_work" | "console" | "settle";
}

export interface QueueList {
  items: QueueItem[];
  consoles: QueueConsole[];
}

export function parseQueueItem(v: unknown): QueueItem | null {
  const o = obj(v);
  const id = str(o, "id");
  if (!id) return null;
  const kind = o.kind === "upload" || o.kind === "archive" || o.kind === "install" ? o.kind : null;
  if (!kind) return null;
  const status = typeof o.status === "string" && QUEUE_STATUSES.includes(o.status) ? o.status : "queued";
  return {
    id,
    console: str(o, "console") ?? "",
    addr: str(o, "addr") ?? str(o, "console") ?? "",
    kind,
    label: str(o, "label") ?? "",
    status: status as QueueStatus,
    request: obj(o.request),
    phase: str(o, "phase"),
    job: str(o, "job"),
    runs: num(o.runs),
    error: str(o, "error"),
    code: str(o, "code"),
    ps4Code: str(o, "ps4_code"),
    titleId: str(o, "title_id"),
    uninstallFirst: str(o, "uninstall_first"),
    info: obj(o.info),
    progress: obj(o.progress),
    position: typeof o.position === "number" ? o.position : undefined,
  };
}

export async function listQueue(addr?: string, opts?: RequestOptions): Promise<QueueList> {
  const json = obj(await request(addr ? `/api/queue?console=${q(addr)}` : "/api/queue", opts));
  const items = (Array.isArray(json.items) ? json.items : [])
    .map(parseQueueItem)
    .filter((i): i is QueueItem => i !== null);
  const consoles = (Array.isArray(json.consoles) ? json.consoles : []).map((c) => {
    const o = obj(c);
    const state = o.state === "running" || o.state === "waiting" ? o.state : "idle";
    const w = o.waiting_for;
    return {
      console: str(o, "console") ?? "",
      state,
      waitingFor: w === "other_work" || w === "console" || w === "settle" ? w : undefined,
    } as QueueConsole;
  });
  return { items, consoles };
}

/** Adds an upload (`{src, dest}`) or an install (`{src}` on this computer, `{path}` on the PS4)
 *  to a PS4's queue. */
export async function addToQueue(
  addr: string,
  kind: QueueKind,
  req: Record<string, string | boolean>,
  extra: { label?: string; position?: number } = {},
  opts?: RequestOptions,
): Promise<QueueItem> {
  const item = parseQueueItem(
    await request("/api/queue", { method: "POST", json: { addr, kind, request: req, ...held(), ...extra }, ...opts }),
  );
  if (!item) throw new EngineError("bad_response", "/api/queue: no item");
  return item;
}

export async function pauseQueueItem(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/queue/${q(id)}/pause`, { method: "POST", ...opts });
}

/** Back in line; for an install of a game the PS4 already has, `reinstall` uninstalls it first and
 *  `over` installs over it. */
export async function resumeQueueItem(
  id: string,
  how: "again" | "reinstall" | "over" = "again",
  opts?: RequestOptions,
): Promise<void> {
  await request(`/api/queue/${q(id)}/resume`, {
    method: "POST",
    json: how === "again" ? {} : { [how]: true },
    ...opts,
  });
}

/** Removes an item; a running upload needs `cancel` (it stops). */
export async function removeQueueItem(id: string, cancel = false, opts?: RequestOptions): Promise<void> {
  await request(`/api/queue/${q(id)}/remove`, {
    method: "POST",
    json: cancel ? { cancel: true } : {},
    ...opts,
  });
}

export async function moveQueueItem(id: string, position: number, opts?: RequestOptions): Promise<void> {
  await request(`/api/queue/${q(id)}/move`, { method: "POST", json: { position }, ...opts });
}

// ---------------------------------------------------------------- Automatic save backups

export interface AutoBackupSettings {
  enabled: boolean;
  /** "" for the engine's own folder. */
  dir: string;
  keep: number;
  intervalMinutes: number;
  /** Also when a PS4 comes back on the network. */
  whenSeen: boolean;
  /** Also when a game closes on the PS4 (left out by an engine that does not know it). */
  whenClosed?: boolean;
  /** The PS4s backed up (addresses). */
  consoles: string[];
  /** Each backup also goes to this folder on a saved server; null: this computer only. */
  server: SaveServer | null;
  /** A notice on the PS4 when a check finishes; left out by an engine that can't show one. */
  notice?: boolean;
  /** Each backup is also copied to this PS4 drive ("" off); left out by an older engine. */
  consoleDrive?: string;
  /** How the backup folder is arranged; left out by an older engine. */
  layout?: BackupLayout;
  /** By user: the game's name in its folder. */
  gameNames?: boolean;
  /** Folders on the PS4 backed up with the saves; left out by an older engine. */
  folders?: string[];
}

export type BackupLayout = "by_game" | "by_user";

/** How the last copies to the PS4 drive went. */
export interface ConsoleCopyStatus {
  at: number;
  copied: number;
  skipped: number;
  failed: number;
  note: string | null;
}

/** Where save backups go on a saved server (`/api/sources`). */
export interface SaveServer {
  source: string;
  folder: string;
}

export interface AutoBackupPass {
  atMs: number;
  backedUp: { titleId: string; folder: string; server?: { ok: boolean; error?: string } }[];
  unchanged: number;
  /** Games left for a later pass: `why` is `game_open` or an error's reason. */
  waiting: { titleId: string; why: string }[];
  error?: string;
  reason?: string;
}

export interface AutoBackupConsole {
  addr: string;
  running: boolean;
  lastPassMs?: number;
  nextPassMs?: number;
  last?: AutoBackupPass;
}

export interface AutoBackupState {
  settings: AutoBackupSettings;
  /** The folder backups go to now. */
  dir: string;
  consoles: AutoBackupConsole[];
  /** The last copies to the PS4 drive. */
  consoleCopy?: ConsoleCopyStatus;
}

function parsePass(v: unknown): AutoBackupPass | undefined {
  const o = obj(v);
  if (typeof o.at_ms !== "number") return undefined;
  const list = (x: unknown) => (Array.isArray(x) ? x.map(obj) : []);
  return {
    atMs: o.at_ms,
    backedUp: list(o.backed_up).map((b) => {
      const sv = b.server === undefined || b.server === null ? null : obj(b.server);
      return {
        titleId: str(b, "title_id") ?? "",
        folder: str(b, "folder") ?? "",
        ...(sv ? { server: { ok: sv.ok === true, error: str(sv, "error") } } : {}),
      };
    }),
    unchanged: num(o.unchanged),
    waiting: list(o.waiting).map((w) => ({ titleId: str(w, "title_id") ?? "", why: str(w, "why") ?? "" })),
    error: str(o, "error"),
    reason: str(o, "reason"),
  };
}

export function parseAutoBackup(v: unknown): AutoBackupState {
  const o = obj(v);
  const s = obj(o.settings);
  return {
    settings: {
      enabled: s.enabled === true,
      dir: str(s, "dir") ?? "",
      keep: num(s.keep) || 5,
      intervalMinutes: num(s.interval_minutes) || 60,
      whenSeen: s.when_seen !== false,
      consoles: Array.isArray(s.consoles) ? s.consoles.filter((c): c is string => typeof c === "string") : [],
      server: str(obj(s.server), "source") ? { source: str(obj(s.server), "source") ?? "", folder: str(obj(s.server), "folder") ?? "" } : null,
      ...(typeof s.when_closed === "boolean" ? { whenClosed: s.when_closed } : {}),
      ...(typeof s.notice === "boolean" ? { notice: s.notice } : {}),
      ...(typeof s.console_drive === "string" ? { consoleDrive: s.console_drive } : {}),
      ...(s.layout === "by_game" || s.layout === "by_user" ? { layout: s.layout } : {}),
      ...(typeof s.game_names === "boolean" ? { gameNames: s.game_names } : {}),
      ...(Array.isArray(s.folders) ? { folders: s.folders.filter((f): f is string => typeof f === "string") } : {}),
    },
    ...(o.console_copy && typeof o.console_copy === "object"
      ? {
          consoleCopy: {
            at: num(obj(o.console_copy).at),
            copied: num(obj(o.console_copy).copied),
            skipped: num(obj(o.console_copy).skipped),
            failed: num(obj(o.console_copy).failed),
            note: str(obj(o.console_copy), "note") ?? null,
          },
        }
      : {}),
    dir: str(o, "dir") ?? "",
    consoles: (Array.isArray(o.consoles) ? o.consoles : []).map((c) => {
      const x = obj(c);
      return {
        addr: str(x, "addr") ?? "",
        running: x.running === true,
        lastPassMs: typeof x.last_pass_ms === "number" ? x.last_pass_ms : undefined,
        nextPassMs: typeof x.next_pass_ms === "number" ? x.next_pass_ms : undefined,
        last: parsePass(x.last),
      };
    }),
  };
}

export async function getAutoBackup(opts?: RequestOptions): Promise<AutoBackupState> {
  return parseAutoBackup(await request("/api/ps4/saves/auto", opts));
}

export interface AutoBackupChange {
  enabled?: boolean;
  dir?: string;
  keep?: number;
  intervalMinutes?: number;
  whenSeen?: boolean;
  whenClosed?: boolean;
  addConsole?: string;
  removeConsole?: string;
  /** null: this computer only. */
  server?: SaveServer | null;
  notice?: boolean;
  consoleDrive?: string;
  layout?: BackupLayout;
  gameNames?: boolean;
  folders?: string[];
}

export async function setAutoBackup(change: AutoBackupChange, opts?: RequestOptions): Promise<AutoBackupState> {
  const json: Record<string, unknown> = {};
  if (change.enabled !== undefined) json.enabled = change.enabled;
  if (change.dir !== undefined) json.dir = change.dir;
  if (change.keep !== undefined) json.keep = change.keep;
  if (change.intervalMinutes !== undefined) json.interval_minutes = change.intervalMinutes;
  if (change.whenSeen !== undefined) json.when_seen = change.whenSeen;
  if (change.whenClosed !== undefined) json.when_closed = change.whenClosed;
  if (change.addConsole !== undefined) json.add_console = change.addConsole;
  if (change.removeConsole !== undefined) json.remove_console = change.removeConsole;
  if (change.server !== undefined) json.server = change.server;
  if (change.notice !== undefined) json.notice = change.notice;
  if (change.consoleDrive !== undefined) json.console_drive = change.consoleDrive;
  if (change.layout !== undefined) json.layout = change.layout;
  if (change.gameNames !== undefined) json.game_names = change.gameNames;
  if (change.folders !== undefined) json.folders = change.folders;
  return parseAutoBackup(await request("/api/ps4/saves/auto", { method: "POST", json, ...opts }));
}

// The record of the automatic backups' runs, as the progress view shows it.

/** A place a backup goes to: this computer, the saved server, the PS4 drive. */
export type BackupPlace = "share" | "drive" | "local";

/** Where one save (or one place of it) stands in a run. */
export type BackupStep = "waiting" | "reading" | "copying" | "checking" | "verified" | "failed" | "skipped";

export interface BackupDestStatus {
  step: BackupStep;
  pct?: number;
  error: string | null;
  file: string | null;
  tries: number;
}

/** One game's saves (or one console folder) in a run. */
export interface BackupRunItem {
  /** `<PS4>|<unit>`: what Retry names. */
  id: string;
  host: string;
  /** `ps4` or `folder`. */
  kind: string;
  title_id: string;
  /** By user: whose saves (0: every user's). */
  user_id: number;
  path: string;
  size: number;
  mtime: number;
  step: BackupStep;
  error: string | null;
  tries: number;
  dests: Partial<Record<BackupPlace, BackupDestStatus>>;
}

export type BackupRunState = "running" | "done" | "stopped" | "cancelled" | "interrupted";

export interface BackupRun {
  id: string;
  host: string;
  trigger: string;
  started_at: number;
  updated_at: number;
  ended_at: number;
  state: BackupRunState;
  reason_code: string | null;
  reason: string | null;
  items: BackupRunItem[];
  unreached: Record<string, string>;
}

export interface BackupPlaceCount {
  verified: number;
  failed: number;
  skipped: number;
  left: number;
  first_error: string | null;
}

export interface BackupRunSummary {
  id: string;
  trigger: string;
  started_at: number;
  ended_at: number;
  state: BackupRunState;
  reason_code: string | null;
  reason: string | null;
  total: number;
  verified: number;
  failed: number;
  skipped: number;
  left: number;
  read_failed: number;
  bytes_total: number;
  bytes_done: number;
  first_error: string | null;
  places: Partial<Record<BackupPlace, BackupPlaceCount>>;
}

export interface BackupRunsView {
  run: BackupRun | null;
  summary: BackupRunSummary | null;
  history: BackupRunSummary[];
  /** The engine's clock (Unix ms) when it answered. */
  now: number;
}

/** The last run whole and the last runs in short. */
export async function backupRuns(opts?: RequestOptions): Promise<BackupRunsView> {
  const o = obj(await request("/api/ps4/saves/auto/runs", { quiet: true, ...opts }));
  return {
    run: o.run && typeof o.run === "object" ? (o.run as BackupRun) : null,
    summary: o.summary && typeof o.summary === "object" ? (o.summary as BackupRunSummary) : null,
    history: Array.isArray(o.history) ? (o.history as BackupRunSummary[]) : [],
    now: num(o.now) || Date.now(),
  };
}

/** The last run in short, running or not. An engine before 14.0.17 answers with the whole view. */
export async function lastBackupRun(opts?: RequestOptions): Promise<{ host: string; summary: BackupRunSummary } | null> {
  const o = obj(await request("/api/ps4/saves/auto/runs?brief=1", { quiet: true, ...opts }));
  if (!o.summary || typeof o.summary !== "object") return null;
  return { host: str(o, "host") || str(obj(o.run), "host") || "", summary: o.summary as BackupRunSummary };
}

/** Stops the passes running now, after the game they are on. */
export async function cancelBackupRuns(opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/saves/auto/runs/cancel", { method: "POST", json: {}, ...opts });
}

/** Continue the last run (`ids` left out) or Retry those items of it. */
export async function backupRunsAgain(ids?: string[], opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/saves/auto/runs/continue", { method: "POST", json: ids ? { ids } : {}, ...opts });
}

/** Where folder backups are listed and restored from. */
export type FolderBackupFrom = "local" | "drive";

export interface FolderBackup {
  file: string;
  /** `YYYY-MM-DD_HHMMSS` (UTC). */
  stamp: string;
  size: number;
  /** `beforerestore`: the copy kept before a restore. */
  tag: string | null;
}

/** Each chosen console folder with its backups in `from`, newest first. */
export async function listFolderBackups(
  addr: string,
  from: FolderBackupFrom,
  opts?: RequestOptions,
): Promise<{ path: string; backups: FolderBackup[] }[]> {
  const o = obj(await request(`/api/ps4/saves/folders?addr=${q(addr)}&from=${from}`, opts));
  return (Array.isArray(o.folders) ? o.folders : []).map((f) => {
    const x = obj(f);
    return {
      path: str(x, "path") ?? "",
      backups: (Array.isArray(x.backups) ? x.backups : []).map((b) => {
        const y = obj(b);
        return { file: str(y, "file") ?? "", stamp: str(y, "stamp") ?? "", size: num(y.size), tag: str(y, "tag") ?? null };
      }),
    };
  });
}

/** Whether a console folder may be chosen: the path made plain, or why not. */
export async function checkBackupFolder(path: string, opts?: RequestOptions): Promise<{ ok: boolean; path?: string; error?: string }> {
  const o = obj(await request(`/api/ps4/saves/folders/check?path=${q(path)}`, opts));
  return { ok: o.ok === true, path: str(o, "path"), error: str(o, "error") };
}

/** Puts a folder backup back where it came from, keeping what is there first. */
export async function restoreFolderBackup(
  r: { addr: string; from: FolderBackupFrom; path: string; file: string },
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/saves/folders/restore", { method: "POST", json: r, timeoutMs: 600000, ...opts });
}

/** Whether save backups can be written to `folder` on the saved server `source`. Not tried on a
 *  PS4 yet. */
export async function testSaveServer(server: SaveServer, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/saves/auto/server-test", { method: "POST", json: server, ...opts });
}

/** A pass for this PS4 now: its changed saves are backed up. */
export async function runAutoBackup(addr: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/saves/auto/run", { method: "POST", json: { addr }, ...opts });
}

/** A save backup on the server that automatic backups also go to. */
export interface ServerSaveVersion {
  /** The PS4's folder there (its address then). */
  console: string;
  version: string;
  /** `20261208-093000`, UTC. */
  created: string;
}

/** One game's backups on the server, newest first; none when no server is chosen. */
export async function listServerSaves(titleId: string, opts?: RequestOptions): Promise<ServerSaveVersion[]> {
  const json = obj(await request(`/api/ps4/saves/server?title_id=${q(titleId)}`, { timeoutMs: 60000, quiet: true, ...opts }));
  return (Array.isArray(json.backups) ? json.backups : []).map((b) => {
    const o = obj(b);
    return { console: str(o, "console") ?? "", version: str(o, "version") ?? "", created: str(o, "created") ?? "" };
  });
}

/** Copies one of them to the engine's computer; resolves with its folder there. */
export async function fetchServerSave(titleId: string, v: ServerSaveVersion, opts?: RequestOptions): Promise<string> {
  const json = obj(
    await request("/api/ps4/saves/server/fetch", {
      method: "POST",
      json: { title_id: titleId, console: v.console, version: v.version },
      timeoutMs: 30 * 60000,
      ...opts,
    }),
  );
  const folder = str(json, "folder");
  if (!folder) throw new EngineError("bad_response", "/api/ps4/saves/server/fetch: no folder");
  return folder;
}

export interface SaveVersion {
  titleId: string;
  folder: string;
  /** `20261208-093000`, UTC. */
  created: string;
  auto: boolean;
  beforeRestore: boolean;
  /** The name someone gave it. */
  name?: string;
  /** The address of the PS4 it was made on, then. */
  console: string;
  /** That PS4's own ID, which stays when its address changes; not every backup has one. */
  consoleId?: string;
  /** Where that PS4 answers since, when it is another address. */
  consoleNow?: string;
  /** Its name on the list of saved PS4s, when the engine knows it. */
  consoleName?: string;
  users: string[];
  files: number;
  bytes: number;
  /** What it shows; none for one of an older engine, or when nothing is known. */
  moment?: SaveMoment;
}

/** What a save backup was: read from the PS4 right after it was made. */
export interface SaveMoment {
  /** What the game says about the save, in its own language. */
  words?: string;
  /** How long the game had been played by then, as the engine counted it. */
  playSecs?: number;
  /** The picture's name ({@link saveMomentUrl}). */
  picture?: string;
  /** The picture is a screenshot from around then, not the save's icon. */
  screenshot: boolean;
}

function parseMoment(v: unknown): SaveMoment | undefined {
  const o = obj(v);
  const m: SaveMoment = {
    words: str(o, "words") || undefined,
    playSecs: num(o.play_secs) || undefined,
    picture: str(o, "picture") || undefined,
    screenshot: o.screenshot === true,
  };
  return m.words || m.playSecs || m.picture ? m : undefined;
}

/** The picture of a backup's moment (a small JPEG). */
export function saveMomentUrl(folder: string, picture: string, baseUrl = ENGINE_URL): string {
  return `${baseUrl}/api/ps4/saves/backups/picture?folder=${q(folder)}&name=${q(picture)}`;
}

/** A restore the engine stopped in the middle of, which it could neither finish nor undo: the save
 *  may not load. */
export interface CutOffRestore {
  titleId: string;
  /** The user's folder on the PS4. */
  user: string;
  save: string;
  /** The PS4's address. */
  console: string;
  /** The folder with the save from before the restore. */
  safetyBackup: string;
  atMs: number;
}

/** The backups in the engine's backup folder (one game's, or all), newest first, and every restore
 *  that was cut off. */
export async function listSaveBackups(
  titleId?: string,
  opts?: RequestOptions,
): Promise<{ dir: string; backups: SaveVersion[]; cutOff: CutOffRestore[] }> {
  const json = obj(
    await request(titleId ? `/api/ps4/saves/backups?title_id=${q(titleId)}` : "/api/ps4/saves/backups", opts),
  );
  const backups = (Array.isArray(json.backups) ? json.backups : []).map((b) => {
    const o = obj(b);
    return {
      titleId: str(o, "title_id") ?? "",
      folder: str(o, "folder") ?? "",
      created: str(o, "created") ?? "",
      auto: o.auto === true,
      beforeRestore: o.before_restore === true,
      name: str(o, "name") ?? undefined,
      console: str(o, "console") ?? "",
      consoleId: str(o, "console_id"),
      consoleNow: str(o, "console_now"),
      consoleName: str(o, "console_name"),
      users: Array.isArray(o.users) ? o.users.filter((u): u is string => typeof u === "string") : [],
      files: num(o.files),
      bytes: num(o.bytes),
      moment: parseMoment(o.moment),
    };
  });
  // Left out by an older engine.
  const cutOff = (Array.isArray(json.cut_off) ? json.cut_off : []).flatMap((c) => {
    const o = obj(c);
    const titleId = str(o, "title_id");
    if (!titleId) return [];
    return [
      {
        titleId,
        user: str(o, "user") ?? "",
        save: str(o, "save") ?? "",
        console: str(o, "console") ?? "",
        safetyBackup: str(o, "safety_backup") ?? "",
        atMs: num(o.at_ms),
      },
    ];
  });
  return { dir: str(json, "dir") ?? "", backups, cutOff };
}

/** Gives one of those backups a name ("" takes it away). */
export async function nameSaveBackup(folder: string, name: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/saves/backups/name", { method: "POST", json: { folder, name }, ...opts });
}

/** Removes one of those backups from this computer. */
export async function deleteSaveBackup(folder: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/saves/backups/delete", { method: "POST", json: { folder }, ...opts });
}

// ---------------------------------------------------------------- Automations (scheduled tasks)

/** One step alone has a name of its own; every other list of steps is `steps`. */
export type ScheduleAction = "save_backup" | "cleanup_scan" | "rest" | "reminder" | "steps";
export type ScheduleRepeat = "daily" | "weekly" | "once";

/** One thing an automation does, in the engine's words (automations.rs). */
export type ScheduleStep =
  | { do: "wake" | "run_queue" | "back_up_saves" | "cleanup_scan" | "rest" | "reminder" }
  | { do: "install_folder"; path: string };

export interface ScheduleStepResult {
  step: string;
  /** It did what it is for. A PS4 left on because it is in use is false. */
  ok: boolean;
  code: string;
  detail: string;
  reason?: string;
  figures: Record<string, unknown>;
}

export interface ScheduleRun {
  atMs: number;
  ok: boolean;
  /** The engine's own words (shown as details). */
  message: string;
  reason?: string;
  figures: Record<string, unknown>;
  /** How each step went; empty for a run of an older engine, or one that was cut off. */
  steps: ScheduleStepResult[];
}

export interface ScheduledTask {
  id: string;
  label: string;
  action: ScheduleAction;
  steps: ScheduleStep[];
  addr?: string;
  repeat: ScheduleRepeat;
  /** `HH:MM` on the clock of `tz` (daily, weekly). */
  time?: string;
  /** The time zone it was made in: `Europe/Berlin`. */
  tz?: string;
  /** 0 Sunday to 6 Saturday. */
  weekdays: number[];
  atMs?: number;
  enabled: boolean;
  last?: ScheduleRun;
  missedMs?: number;
  nextMs?: number;
  running: boolean;
}

/** The step each single action is. */
const ACTION_STEP: Readonly<Record<string, ScheduleStep["do"] | null>> = {
  save_backup: "back_up_saves",
  cleanup_scan: "cleanup_scan",
  rest: "rest",
  reminder: "reminder",
  steps: null,
};
const STEPS: readonly string[] = ["wake", "install_folder", "run_queue", "back_up_saves", "cleanup_scan", "rest", "reminder"];
const SCHEDULE_REPEATS: readonly string[] = ["daily", "weekly", "once"];

/** Minutes east of UTC on this device's clock (what the engine counts task times in). */
export function tzOffsetMin(d = new Date()): number {
  return -d.getTimezoneOffset();
}

/** This device's time zone, by its name; undefined when it doesn't say. */
export function timeZone(): string | undefined {
  return Intl.DateTimeFormat().resolvedOptions().timeZone || undefined;
}

function parseSteps(v: unknown, action: string): ScheduleStep[] {
  const alone = ACTION_STEP[action];
  // An engine from before the steps does not send them.
  if (!Array.isArray(v)) return alone ? [{ do: alone } as ScheduleStep] : [];
  return v.map(obj).flatMap((s): ScheduleStep[] => {
    const what = str(s, "do");
    if (!what || !STEPS.includes(what)) return [];
    return [(what === "install_folder" ? { do: what, path: str(s, "path") ?? "" } : { do: what }) as ScheduleStep];
  });
}

function parseStepResult(v: unknown): ScheduleStepResult {
  const o = obj(v);
  return {
    step: str(o, "step") ?? "",
    ok: o.ok === true,
    code: str(o, "code") ?? "",
    detail: str(o, "detail") ?? "",
    reason: str(o, "reason"),
    figures: obj(o.figures),
  };
}

export function parseScheduledTask(v: unknown): ScheduledTask | null {
  const o = obj(v);
  const id = str(o, "id");
  if (!id || typeof o.action !== "string" || !(o.action in ACTION_STEP)) return null;
  if (typeof o.repeat !== "string" || !SCHEDULE_REPEATS.includes(o.repeat)) return null;
  const last = obj(o.last);
  return {
    id,
    label: str(o, "label") ?? "",
    action: o.action as ScheduleAction,
    steps: parseSteps(o.steps, o.action),
    addr: str(o, "addr"),
    repeat: o.repeat as ScheduleRepeat,
    time: str(o, "time"),
    tz: str(o, "tz"),
    weekdays: Array.isArray(o.weekdays) ? o.weekdays.filter((d): d is number => typeof d === "number") : [],
    atMs: typeof o.at_ms === "number" ? o.at_ms : undefined,
    enabled: o.enabled === true,
    last:
      typeof last.at_ms === "number"
        ? {
            atMs: last.at_ms,
            ok: last.ok === true,
            message: str(last, "message") ?? "",
            reason: str(last, "reason"),
            figures: obj(last.figures),
            steps: Array.isArray(last.steps) ? last.steps.map(parseStepResult) : [],
          }
        : undefined,
    missedMs: typeof o.missed_ms === "number" ? o.missed_ms : undefined,
    nextMs: typeof o.next_ms === "number" ? o.next_ms : undefined,
    running: o.running === true,
  };
}

/** The tasks; this device's clock goes with the call, for the tasks that have no time zone yet. */
export async function listSchedules(opts?: RequestOptions): Promise<ScheduledTask[]> {
  const tz = timeZone();
  const clock = `tz_offset_min=${tzOffsetMin()}${tz ? `&tz=${q(tz)}` : ""}`;
  const json = obj(await request(`/api/schedules?${clock}`, opts));
  return (Array.isArray(json.tasks) ? json.tasks : [])
    .map(parseScheduledTask)
    .filter((t): t is ScheduledTask => t !== null);
}

export interface ScheduleFields {
  label?: string;
  steps?: ScheduleStep[];
  addr?: string;
  repeat?: ScheduleRepeat;
  time?: string;
  /** The time zone `time` is in. */
  tz?: string;
  weekdays?: number[];
  atMs?: number;
  enabled?: boolean;
  clearMissed?: boolean;
}

function scheduleJson(f: ScheduleFields): Record<string, unknown> {
  const j: Record<string, unknown> = { tz_offset_min: tzOffsetMin() };
  if (f.label !== undefined) j.label = f.label;
  if (f.steps !== undefined) j.steps = f.steps;
  if (f.addr !== undefined) j.addr = f.addr;
  if (f.repeat !== undefined) j.repeat = f.repeat;
  if (f.time !== undefined) j.time = f.time;
  if (f.tz !== undefined) j.tz = f.tz;
  if (f.weekdays !== undefined) j.weekdays = f.weekdays;
  if (f.atMs !== undefined) j.at_ms = f.atMs;
  if (f.enabled !== undefined) j.enabled = f.enabled;
  if (f.clearMissed) j.clear_missed = true;
  return j;
}

export async function addSchedule(f: ScheduleFields, opts?: RequestOptions): Promise<ScheduledTask> {
  const t = parseScheduledTask(await request("/api/schedules", { method: "POST", json: scheduleJson(f), ...opts }));
  if (!t) throw new EngineError("bad_response", "/api/schedules: no task");
  return t;
}

export async function updateSchedule(id: string, f: ScheduleFields, opts?: RequestOptions): Promise<void> {
  await request(`/api/schedules/${q(id)}`, { method: "POST", json: scheduleJson(f), ...opts });
}

export async function removeSchedule(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/schedules/${q(id)}/remove`, { method: "POST", ...opts });
}

export async function runSchedule(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/schedules/${q(id)}/run`, { method: "POST", ...opts });
}

/** Ends a running automation after the step it is at. */
export async function stopSchedule(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/schedules/${q(id)}/stop`, { method: "POST", ...opts });
}

// ---------------------------------------------------------------- Network check and speed test

export type NetLinkKind = "wired" | "wifi" | "vpn" | "virtual" | "unknown";

export interface NetDoctor {
  host: {
    iface?: string;
    kind: NetLinkKind;
    /** A cable's speed in Mb/s, when the system says. */
    linkMbps?: number;
    mtu?: number;
    /** Why the link could not be read: mobile, container, no_route, unreadable. */
    skip?: string;
    detail?: string;
  };
  inContainer: boolean;
  /** How long a connection to the PS4's helper took to open (the middle of a few), ms. */
  replyMs?: number;
  replySamples: number;
}

export function parseNetDoctor(v: unknown): NetDoctor {
  const o = obj(v);
  const h = obj(o.host);
  const kinds: readonly string[] = ["wired", "wifi", "vpn", "virtual", "unknown"];
  return {
    host: {
      iface: str(h, "iface"),
      kind: typeof h.kind === "string" && kinds.includes(h.kind) ? (h.kind as NetLinkKind) : "unknown",
      linkMbps: typeof h.link_mbps === "number" ? h.link_mbps : undefined,
      mtu: typeof h.mtu === "number" ? h.mtu : undefined,
      skip: str(h, "skip"),
      detail: str(h, "detail"),
    },
    inContainer: o.in_container === true,
    replyMs: typeof o.reply_ms === "number" ? o.reply_ms : undefined,
    replySamples: num(o.reply_samples),
  };
}

/** This computer's link toward the PS4 and how fast the PS4 answers (nothing is sent to it). */
export async function getNetDoctor(addr: string, opts?: RequestOptions): Promise<NetDoctor> {
  return parseNetDoctor(await request(`/api/net/doctor?addr=${q(addr)}`, { timeoutMs: 30000, ...opts }));
}

/** This computer's way to a PS4 that does not answer. Null: not known, so nothing is said of it. */
export interface NetWay {
  /** The VPN or tunnel the connection would go through. */
  vpn: string | null;
  /** Whether the address is on one of this computer's own networks. */
  sameNetwork: boolean | null;
  /** This computer's own address on the way there. */
  own: string | null;
}

export async function getNetWay(addr: string, opts?: RequestOptions): Promise<NetWay> {
  const o = obj(await request(`/api/net/way?addr=${q(addr)}`, { timeoutMs: 8000, ...opts }));
  return {
    vpn: str(o, "vpn") || null,
    sameNetwork: typeof o.same_network === "boolean" ? o.same_network : null,
    own: str(o, "own") || null,
  };
}

export interface SpeedTest {
  id: string;
  state: "running" | "done" | "failed" | "cancelled";
  phase: "preparing" | "upload" | "download" | "cleanup" | "done";
  bytes: number;
  moved: number;
  upBps?: number;
  downBps?: number;
  error?: string;
  reason?: string;
  cleaned?: boolean;
}

export function parseSpeedTest(v: unknown): SpeedTest {
  const o = obj(v);
  const states: readonly string[] = ["running", "done", "failed", "cancelled"];
  const phases: readonly string[] = ["preparing", "upload", "download", "cleanup", "done"];
  return {
    id: str(o, "id") ?? "",
    state: (typeof o.state === "string" && states.includes(o.state) ? o.state : "running") as SpeedTest["state"],
    phase: (typeof o.phase === "string" && phases.includes(o.phase) ? o.phase : "preparing") as SpeedTest["phase"],
    bytes: num(o.bytes),
    moved: num(o.moved),
    upBps: typeof o.up_bps === "number" ? o.up_bps : undefined,
    downBps: typeof o.down_bps === "number" ? o.down_bps : undefined,
    error: str(o, "error"),
    reason: str(o, "reason"),
    cleaned: typeof o.cleaned === "boolean" ? o.cleaned : undefined,
  };
}

/** Measures the speed to and from the PS4 with a test file in /data/ps4upload (removed after). */
export async function startSpeedTest(addr: string, sizeMib: number, opts?: RequestOptions): Promise<SpeedTest> {
  return parseSpeedTest(
    await request("/api/net/speed-test", { method: "POST", json: { addr, size_mib: sizeMib }, ...opts }),
  );
}

export async function speedTestStatus(id: string, opts?: RequestOptions): Promise<SpeedTest> {
  return parseSpeedTest(await request(`/api/net/speed-test/${q(id)}`, opts));
}

export async function cancelSpeedTest(id: string, opts?: RequestOptions): Promise<SpeedTest> {
  return parseSpeedTest(await request(`/api/net/speed-test/${q(id)}/cancel`, { method: "POST", ...opts }));
}

// ---------------------------------------------------------------- Processes and ports

export type ProcessKind = "app" | "payload" | "system";
/** Why the helper never stops a process: its own, the kernel's, or one of the PS4's own. */
export type ProcessGuard = "helper" | "kernel" | "system";

export interface Ps4Process {
  pid: number;
  name: string;
  titleId: string;
  memoryMib: number;
  threads: number;
  kind: ProcessKind;
  isSelf: boolean;
  /** null: the helper may stop it (after the person confirms). */
  protected: ProcessGuard | null;
}

export function parseProcess(v: unknown): Ps4Process | null {
  const o = obj(v);
  if (typeof o.pid !== "number" || !Number.isInteger(o.pid)) return null;
  const kind: ProcessKind = o.kind === "app" || o.kind === "payload" ? o.kind : "system";
  const guard: ProcessGuard | null =
    o.protected === "helper" || o.protected === "kernel"
      ? o.protected
      : o.protected === "system" || o.protected === "system_core"
        ? "system"
        : null;
  return {
    pid: o.pid,
    name: str(o, "name") ?? "",
    titleId: str(o, "title_id") ?? "",
    memoryMib: num(o.memory_mib),
    threads: num(o.threads),
    kind,
    isSelf: o.is_self === true,
    protected: guard,
  };
}

/** The PS4's processes. An older helper: 501 `unsupported` (`needsNewerHelper`). */
export async function listProcesses(addr: string, opts?: RequestOptions): Promise<Ps4Process[]> {
  const json = obj(await request(`/api/ps4/process/list?addr=${q(addr)}`, opts));
  const list = Array.isArray(json.procs) ? json.procs : [];
  return list.map(parseProcess).filter((p): p is Ps4Process => p !== null);
}

export interface PlayedTitle {
  titleId: string;
  name?: string;
  secs: number;
  /** The game's whole time, whatever was asked about: as counted, or as set and what came after. */
  total: number;
  /** The whole time was set by hand. */
  chosen: boolean;
}

/** How long the games on a PS4 were played, as far as the engine saw it (not the PS4's own count). */
export interface PlayHistory {
  /** `secs`: in the time asked about; 0 for a game whose whole time was only set by hand. */
  titles: PlayedTitle[];
  /** The engine knows this PS4, so a game's whole time can be set. False with an older engine. */
  canSet: boolean;
  /** When the first of it was counted (ms); null: nothing yet. */
  since: number | null;
  /** The last 32 days (or all that was asked about) hour by hour: when the hour began (ms), and seconds by game. */
  hours: { at: number; secs: Record<string, number> }[];
}

/** The play time from `from` until `to` (ms); left out: all of it. `everyHour`: the hours of all
 *  that time, not of the last 32 days. The PS4 can be off. */
export async function playHistory(
  addr: string,
  range: { from?: number; to?: number; everyHour?: boolean } = {},
  opts?: RequestOptions,
): Promise<PlayHistory> {
  const secs = (name: string, ms?: number) => (ms === undefined ? "" : `&${name}=${Math.floor(ms / 1000)}`);
  const path = `/api/ps4/play-history?addr=${q(addr)}${secs("from", range.from)}${secs("to", range.to)}${range.everyHour ? "&every_hour=true" : ""}`;
  const json = obj(await request(path, opts));
  const list = (v: unknown) => (Array.isArray(v) ? v.map(obj) : []);
  return {
    titles: list(json.titles).flatMap((t) => {
      const titleId = str(t, "title_id");
      if (!titleId) return [];
      const secs = num(t.secs);
      const total = typeof t.total_secs === "number" ? t.total_secs : secs;
      return [{ titleId, name: str(t, "name") || undefined, secs, total, chosen: t.chosen === true }];
    }),
    canSet: json.kept === true,
    since: typeof json.since === "number" ? json.since * 1000 : null,
    hours: list(json.hours).map((h) => ({
      at: num(h.at) * 1000,
      secs: Object.fromEntries(Object.entries(obj(h.secs)).map(([id, s]) => [id, num(s)])),
    })),
  };
}

/** Sets a game's whole play time on this PS4 (seconds); null: what was counted again. Answers the new total. */
export async function setPlayTotal(
  addr: string,
  titleId: string,
  secs: number | null,
  opts?: RequestOptions,
): Promise<{ total: number; chosen: boolean }> {
  const json = obj(await request("/api/ps4/play-history/total", { method: "POST", json: { addr, title_id: titleId, secs }, ...opts }));
  return { total: num(json.total_secs), chosen: json.chosen === true };
}

/** Forgets the play time the engine counted for this PS4, and what was set by hand. */
export async function resetPlayHistory(addr: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/play-history/reset", { method: "POST", json: { addr }, ...opts });
}

/** Stops one game, app or homebrew payload. Any other process is refused: 403 `protected`; the pid names another process
 *  than `name` now: 409 `changed`; gone: 404 `not_found`. */
export async function killProcess(addr: string, pid: number, name: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/process/kill", { method: "POST", json: { addr, pid, name }, ...opts });
}

export interface ShellResult {
  exitCode: number | null;
  timedOut: boolean;
  /** What it printed, at most about 30 KiB (`truncated`: the rest was cut off). */
  stdout: string;
  truncated: boolean;
  /** Where the next command runs. */
  cwd: string;
}

/** One command of the helper's built-in shell. Another computer than the engine's: 403
 *  `local_only`; an older helper: 501 `unsupported`. */
export async function shellRun(
  addr: string,
  cmd: string,
  sessionId: string,
  cwd: string,
  opts?: RequestOptions,
): Promise<ShellResult> {
  const o = obj(
    await request("/api/ps4/shell/run", {
      method: "POST",
      json: { addr, cmd, session_id: sessionId, cwd, timeout_s: 60 },
      // The engine answers first (a search in the helper stops after 30 s).
      timeoutMs: 70_000,
      ...opts,
    }),
  );
  return {
    exitCode: typeof o.exit_code === "number" ? o.exit_code : null,
    timedOut: o.timed_out === true,
    stdout: str(o, "stdout") ?? "",
    truncated: o.truncated === true,
    cwd: str(o, "cwd") ?? cwd,
  };
}

export interface PortInUse {
  port: number;
  proto: "tcp" | "udp";
}

export interface PortsInUse {
  ports: PortInUse[];
  /** The ports that were checked (a fixed list of the ones that matter for homebrew and the app). */
  checked: number[];
  complete: boolean;
}

/** Which of a fixed list of ports something on the PS4 holds. */
export async function listPorts(addr: string, opts?: RequestOptions): Promise<PortsInUse> {
  const json = obj(await request(`/api/ps4/net/ports?addr=${q(addr)}`, { timeoutMs: 20_000, ...opts }));
  const list = Array.isArray(json.ports) ? json.ports : [];
  const ports: PortInUse[] = [];
  for (const p of list) {
    const o = obj(p);
    if (typeof o.port !== "number") continue;
    ports.push({ port: o.port, proto: o.proto === "udp" ? "udp" : "tcp" });
  }
  ports.sort((a, b) => a.port - b.port || a.proto.localeCompare(b.proto));
  const checked = Array.isArray(json.checked) ? json.checked.filter((n): n is number => typeof n === "number") : [];
  return { ports, checked, complete: json.complete !== false };
}

// ---------------------------------------------------------------- Messages on the PS4's screen

/** The longest message the PS4 is sent, in characters. */
export const TOAST_MAX_CHARS = 120;

export interface HelperNotification {
  seq: number;
  /** Unix seconds (the PS4's clock). */
  time: number;
  text: string;
}

/** Shows a notification on the PS4's screen. */
export async function sendToast(addr: string, text: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/toast", { method: "POST", json: { addr, text }, ...opts });
}

/** The notifications the helper showed since it started, oldest first. */
export async function listHelperNotifications(addr: string, opts?: RequestOptions): Promise<HelperNotification[]> {
  const json = obj(await request(`/api/ps4/notif/list?addr=${q(addr)}`, opts));
  const list = Array.isArray(json.notifications) ? json.notifications : [];
  const out: HelperNotification[] = [];
  for (const item of list) {
    const o = obj(item);
    if (typeof o.seq !== "number") continue;
    out.push({ seq: o.seq, time: num(o.time), text: typeof o.text === "string" ? o.text : "" });
  }
  return out;
}

/** Empties the helper's list (the PS4's screen is not touched); how many there were. */
export async function clearHelperNotifications(addr: string, opts?: RequestOptions): Promise<number> {
  const json = obj(await request("/api/ps4/notif/clear", { method: "POST", json: { addr }, ...opts }));
  return num(json.removed);
}

/** Forgets the installs that ended on a PS4; running ones stay. */
export async function clearInstallHistory(addr: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/install/history/clear", { method: "POST", json: { addr }, ...opts });
}

/** Puts renamed or organized packages back (`from`: where each is now, `to`: where it was). */
export async function undoRename(
  moves: { from: string; to: string }[],
  opts?: RequestOptions,
): Promise<{ undone: number; failed: number }> {
  const json = obj(
    await request("/api/library/rename/undo", { method: "POST", json: { moves }, timeoutMs: 180000, ...opts }),
  );
  return { undone: num(json.undone), failed: Array.isArray(json.failed) ? json.failed.length : 0 };
}

/** A place on the engine's computer Files offers first. */
export interface LocalRoot {
  path: string;
  name: string;
  kind: "home" | "folder" | "drive";
}

export interface LocalEntry {
  name: string;
  kind: "dir" | "file" | "link";
  size: number;
  /** Unix seconds. */
  mtime: number;
}

export async function listLocalRoots(opts?: RequestOptions): Promise<LocalRoot[]> {
  const json = obj(await request("/api/local/roots", opts));
  const out: LocalRoot[] = [];
  for (const v of Array.isArray(json.roots) ? json.roots : []) {
    const o = obj(v);
    const path = str(o, "path");
    if (!path) continue;
    const kind = o.kind === "home" || o.kind === "drive" ? o.kind : "folder";
    out.push({ path, name: str(o, "name") ?? path, kind });
  }
  return out;
}

/** One folder on the engine's computer: names, sizes and times (folders first). */
export async function listLocalDir(
  path: string,
  hidden = false,
  opts?: RequestOptions,
): Promise<{ path: string; parent: string | null; entries: LocalEntry[]; truncated: boolean }> {
  const q2 = new URLSearchParams({ path, ...(hidden ? { hidden: "1" } : {}) });
  const json = obj(await request(`/api/local/list?${q2}`, opts));
  const entries: LocalEntry[] = [];
  for (const v of Array.isArray(json.entries) ? json.entries : []) {
    const o = obj(v);
    const name = str(o, "name");
    if (!name) continue;
    const kind = o.kind === "dir" || o.kind === "link" ? o.kind : "file";
    entries.push({ name, kind, size: num(o.size), mtime: num(o.mtime) });
  }
  return { path: str(json, "path") ?? path, parent: str(json, "parent") ?? null, entries, truncated: json.truncated === true };
}

/** One change the API made: when, what, on which PS4, who asked, how it ended. */
export interface AuditEntry {
  atMs: number;
  method: string;
  path: string;
  addr?: string;
  /** "app", "mcp" (an AI assistant), "queue" or "schedule". */
  via: string;
  status: number;
  ms: number;
}

/** The audit log, newest first. */
export async function getAuditLog(limit = 500, opts?: RequestOptions): Promise<AuditEntry[]> {
  const json = obj(await request(`/api/audit?limit=${limit}`, opts));
  const out: AuditEntry[] = [];
  for (const v of Array.isArray(json.entries) ? json.entries : []) {
    const o = obj(v);
    const path = str(o, "path");
    if (!path) continue;
    out.push({
      atMs: num(o.at_ms),
      method: str(o, "method") ?? "",
      path,
      addr: str(o, "addr"),
      via: str(o, "via") ?? "app",
      status: num(o.status),
      ms: num(o.ms),
    });
  }
  return out;
}

/** A save set on a USB drive in the PS4's own layout (PS4/SAVEDATA/<account>/<folder>). */
export interface UsbSaveSet {
  account: string;
  folder: string;
  titleId: string;
  size: number;
  saves: number;
}

export async function listUsbSaves(addr: string, opts?: RequestOptions): Promise<{ usb: string; sets: UsbSaveSet[] }[]> {
  const json = obj(await request(`/api/ps4/saves/usb?addr=${q(addr)}`, { timeoutMs: 60000, ...opts }));
  const out: { usb: string; sets: UsbSaveSet[] }[] = [];
  for (const d of Array.isArray(json.drives) ? json.drives : []) {
    const o = obj(d);
    const usb = str(o, "usb");
    if (!usb) continue;
    const sets: UsbSaveSet[] = [];
    for (const t of Array.isArray(o.titles) ? o.titles : []) {
      const x = obj(t);
      const account = str(x, "account");
      const folder = str(x, "folder");
      if (!account || !folder) continue;
      sets.push({
        account,
        folder,
        titleId: str(x, "title_id") ?? folder.slice(0, 9),
        size: num(x.size),
        saves: Array.isArray(x.saves) ? x.saves.length : 0,
      });
    }
    out.push({ usb, sets });
  }
  return out;
}

/** Restores a USB save set onto this PS4 (the user with that account, or `toUser`). */
export async function importUsbSave(
  addr: string,
  set: { usb: string; account: string; folder: string; titleId: string },
  toUser?: string,
  opts?: RequestOptions,
): Promise<SaveRestore> {
  const json = obj(
    await request("/api/ps4/saves/usb/import", {
      method: "POST",
      json: { addr, usb: set.usb, account: set.account, folder: set.folder, ...(toUser ? { to_user: toUser } : {}) },
      timeoutMs: 600000,
      ...opts,
    }),
  );
  return parseRestore(json, set.titleId);
}

/** Copies a game's saves to a USB drive in the PS4's layout; the uploads to follow. */
export async function exportSavesToUsb(
  addr: string,
  usb: string,
  titleId: string,
  opts?: RequestOptions,
): Promise<{ transfers: string[]; skipped: number }> {
  const json = obj(
    await request("/api/ps4/saves/usb/export", {
      method: "POST",
      json: { addr, usb, title_id: titleId },
      timeoutMs: 600000,
      ...opts,
    }),
  );
  const transfers = Array.isArray(json.transfers) ? json.transfers.filter((x): x is string => typeof x === "string") : [];
  return { transfers, skipped: Array.isArray(json.skipped) ? json.skipped.length : 0 };
}

/** Copies a game's saves from `addr` to the PS4 at `to`, users matched by account. */
export async function copySavesTo(addr: string, to: string, titleId: string, opts?: RequestOptions): Promise<SaveRestore> {
  const json = obj(
    await request("/api/ps4/saves/copy-to", {
      method: "POST",
      json: { addr, to, title_id: titleId },
      timeoutMs: 600000,
      ...opts,
    }),
  );
  return parseRestore(json, titleId);
}

/** Puts one user's save of a game into their save of another version of it, the way a restore goes.
 *  No save of the other version, or not in every slot: 409 `no_target_save`. */
export async function convertSave(addr: string, user: string, titleId: string, toTitle: string, opts?: RequestOptions): Promise<SaveRestore> {
  const json = obj(
    await request("/api/ps4/saves/convert", {
      method: "POST",
      json: { addr, user, title_id: titleId, to_title: toTitle },
      timeoutMs: 600000,
      ...opts,
    }),
  );
  return parseRestore(json, toTitle);
}

// ---------------------------------------------------------------- Copy to another PS4

/** What copying a file or folder to another PS4 would move, and what is there already. */
export interface CopyToCheck {
  /** Where it goes on the other PS4. */
  target: string;
  folder: boolean;
  files: number;
  bytes: number;
  /** Symbolic links, which are left out. */
  links: number;
  /** Something with that name is there already... */
  exists: boolean;
  /** ...and can be copied over. */
  replaceable: boolean;
  freeBytes: number;
  fits: boolean;
}

/** Looks at copying `path` on the PS4 `addr` into the folder `dest` of the PS4 `to`. Changes
 *  nothing. A big folder takes a while to count; `signal` stops it. */
export async function checkCopyTo(addr: string, path: string, to: string, dest: string, signal?: AbortSignal): Promise<CopyToCheck> {
  const o = obj(
    await request("/api/ps4/fs/copy-to/check", {
      method: "POST",
      json: { addr, path, to, dest },
      quiet: true,
      timeoutMs: 3600000,
      // Closing the dialog (`signal`) ends it, and the engine stops looking.
      fetchImpl: (input, init) => fetch(input, signal ? { ...init, signal } : init),
    }),
  );
  return {
    target: str(o, "target") ?? "",
    folder: o.folder === true,
    files: num(o.files),
    bytes: num(o.bytes),
    links: num(o.links),
    exists: o.exists === true,
    replaceable: o.replaceable === true,
    freeBytes: num(o.free_bytes),
    fits: o.fits === true,
  };
}

/** Starts that copy, through this computer; its transfer's id (`listTransfers` follows it). */
export async function startCopyTo(
  addr: string,
  path: string,
  to: string,
  dest: string,
  overwrite = false,
  opts?: RequestOptions,
  /** Takes up a copy another device started (`jobId`: its transfer's), ending it there first. */
  take?: { jobId: string },
): Promise<string> {
  const body = take
    ? { addr, path, to, dest, overwrite: true, job_id: take.jobId, adopt: "take" }
    : { addr, path, to, dest, overwrite, ...held() };
  const json = obj(
    await request("/api/ps4/fs/copy-to", { method: "POST", json: body, timeoutMs: 60000, ...opts }),
  );
  const id = str(json, "id");
  if (!id) throw new EngineError("bad_response", "/api/ps4/fs/copy-to: no id");
  return id;
}

/** A copy between two PS4s, as the receiving PS4 keeps it for every device that uses it. */
export interface RemoteSend {
  /** Its upload job's id (a transfer's `jobId`). */
  txId: string;
  /** The PS4 it is read from and the one it goes to, as the device running it names them. */
  from: string;
  to: string;
  src: string;
  dest: string;
  /** The device that runs or ran it. */
  ownerName: string;
  /** Started from this engine. */
  mine: boolean;
  /** `mine`: running here; else running on another device, paused there, or stopped. */
  cls: "mine" | "running_elsewhere" | "paused" | "interrupted";
  bytesDone: number;
  bytesTotal: number;
  updatedMs: number;
  error: string | null;
  canTakeOver: boolean;
  canWatch: boolean;
}

const SEND_CLASSES: readonly string[] = ["mine", "running_elsewhere", "paused", "interrupted"];

export function parseRemoteSends(v: unknown): { supported: boolean; sends: RemoteSend[] } {
  const o = obj(v);
  const sends = (Array.isArray(o.sends) ? o.sends : []).flatMap((x): RemoteSend[] => {
    const r = obj(x);
    const txId = str(r, "tx_id");
    const cls = typeof r.class === "string" && SEND_CLASSES.includes(r.class) ? (r.class as RemoteSend["cls"]) : null;
    if (!txId || !cls) return [];
    return [
      {
        txId,
        from: str(r, "from") ?? "",
        to: str(r, "to") ?? "",
        src: str(r, "src") ?? "",
        dest: str(r, "dest") ?? "",
        ownerName: str(r, "owner_name") ?? "",
        mine: r.mine === true,
        cls,
        bytesDone: num(r.bytes_done),
        bytesTotal: num(r.bytes_total),
        updatedMs: num(r.updated_ms),
        error: str(r, "error") ?? null,
        canTakeOver: r.can_take_over === true,
        canWatch: r.can_watch === true,
      },
    ];
  });
  return { supported: o.supported === true, sends };
}

/** The copies into the PS4 at `addr` that some device started. */
export async function fetchRemoteSends(addr: string, opts?: RequestOptions): Promise<{ supported: boolean; sends: RemoteSend[] }> {
  return parseRemoteSends(await request(`/api/transfers/remote?addr=${q(addr)}`, { quiet: true, ...opts }));
}

/** The game pictures the engine keeps on this computer. */
export async function getIconCache(opts?: RequestOptions): Promise<{ files: number; bytes: number }> {
  const o = obj(await request("/api/ps4/games/icon-cache", opts));
  return { files: num(o.files), bytes: num(o.bytes) };
}

/** Removes them; each is read from its PS4 again when next shown. What is left (none). */
export async function clearIconCache(opts?: RequestOptions): Promise<{ files: number; bytes: number }> {
  const o = obj(await request("/api/ps4/games/icon-cache/clear", { method: "POST", ...opts }));
  return { files: num(o.files), bytes: num(o.bytes) };
}

/** Deletes the partial files an unfinished transfer left on a PS4 (one already gone is fine). */
export async function discardUnfinished(addr: string, jobId: string, opts?: RequestOptions): Promise<void> {
  try {
    await request("/api/ps4/unfinished/discard", { method: "POST", json: { addr, job_id: jobId }, ...opts });
  } catch (e) {
    if (!(e instanceof EngineError && e.reason === "not_found")) throw e;
  }
}

// ---------------------------------------------------------------- Copy, move, permissions, text files

/** A copy (or a move to another drive) runs as a job on the PS4 (`listJobs` follows it); a move
 *  on one drive is a rename, done at once (`job` undefined). */
export interface CopyStarted {
  job?: string;
}

/** Copies `from` to the new path `to` on the PS4 itself, as a job. */
export async function copyPath(
  addr: string,
  from: string,
  to: string,
  overwrite = false,
  opts?: RequestOptions,
): Promise<CopyStarted> {
  const json = obj(await request("/api/ps4/fs/copy", { method: "POST", json: { addr, from, to, overwrite }, timeoutMs: JOB_START_TIMEOUT_MS, ...opts }));
  return { job: str(json, "job") };
}

/** Moves `from` to `to` on the PS4: a rename on one drive, a job to another. */
export async function movePath(
  addr: string,
  from: string,
  to: string,
  overwrite = false,
  opts?: RequestOptions,
): Promise<CopyStarted> {
  const json = obj(await request("/api/ps4/fs/move", { method: "POST", json: { addr, from, to, overwrite }, timeoutMs: JOB_START_TIMEOUT_MS, ...opts }));
  return { job: str(json, "job") };
}

/** Sets one file's or folder's permissions (octal digits such as "755"). */
export async function chmodPath(addr: string, path: string, mode: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/fs/chmod", { method: "POST", json: { addr, path, mode }, ...opts });
}

/** The largest text file the app writes on the PS4. */
export const TEXT_FILE_MAX = 1 << 20;

/** Writes a small text file on the PS4; an existing one only with `overwrite` (else 409 `exists`). */
export async function writeTextFile(
  addr: string,
  path: string,
  text: string,
  overwrite = false,
  opts?: RequestOptions,
): Promise<void> {
  await request("/api/ps4/fs/write", { method: "POST", json: { addr, path, text, overwrite }, ...opts });
}

// ---------------------------------------------------------------- Stopping an install, ejecting a USB drive

/** Stops an install the PS4 accepted (its `task`); `unregistered` false: stopped, but the PS4 may
 *  still list it under Downloads. The helper knows only installs it started: 404 `not_found`. */
export async function cancelInstall(addr: string, task: string, opts?: RequestOptions): Promise<{ unregistered: boolean }> {
  const n = Number(task);
  const json = obj(await request("/api/ps4/install/cancel", { method: "POST", json: { addr, task: n }, ...opts }));
  return { unregistered: json.unregistered === true };
}

/** Unmounts a USB drive (`/mnt/usb0` .. `/mnt/usb7`) so it can be pulled out; in use: 409 `busy`. */
export async function ejectUsb(addr: string, mountPoint: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/usb/eject", { method: "POST", json: { addr, mount_point: mountPoint }, ...opts });
}

// ---------------------------------------------------------------- The registry (read only)

export interface RegistrySnapshot {
  name: string;
  keys: number;
  complete: boolean;
}

/** Reads the user in front's settings and the system settings and keeps them in the engine as
 *  `name` (read only on the PS4; it takes a while). */
export async function registrySnapshot(addr: string, name: string, opts?: RequestOptions): Promise<RegistrySnapshot> {
  const json = obj(
    await request("/api/ps4/registry/snapshot", { method: "POST", json: { addr, name }, timeoutMs: 240_000, ...opts }),
  );
  return { name: str(json, "name") ?? name, keys: num(json.keys), complete: json.complete !== false };
}

export interface RegistryChange {
  keyHex: string;
  change: "added" | "removed" | "changed";
  before: Record<string, unknown> | null;
  after: Record<string, unknown> | null;
}

/** What changed since snapshot `name` (the PS4 read again the same way); `update` keeps the new
 *  read as `name`. */
export async function registryDiff(addr: string, name: string, update = false, opts?: RequestOptions): Promise<RegistryChange[]> {
  const json = obj(
    await request("/api/ps4/registry/diff", { method: "POST", json: { addr, name, update }, timeoutMs: 240_000, ...opts }),
  );
  const list = Array.isArray(json.changes) ? json.changes : [];
  const out: RegistryChange[] = [];
  for (const c of list) {
    const o = obj(c);
    const change = o.change === "added" || o.change === "removed" ? o.change : "changed";
    out.push({
      keyHex: str(o, "key_hex") ?? "",
      change,
      before: o.before && typeof o.before === "object" ? (o.before as Record<string, unknown>) : null,
      after: o.after && typeof o.after === "object" ? (o.after as Record<string, unknown>) : null,
    });
  }
  return out;
}

// ---------------------------------------------------------------- Kernel log and clock

/** The newest text of the PS4 kernel's log (its message buffer). */
export async function getKernelLog(addr: string, opts?: RequestOptions): Promise<string> {
  const json = obj(await request(`/api/ps4/syslog?addr=${q(addr)}`, opts));
  return typeof json.text === "string" ? json.text : "";
}

/** How much the helper writes to its logs: 1 errors only … 3 normal … 5 everything. A level above
 *  3 goes back to 3 after `untilS` seconds (0: no end set). */
export interface HelperLogLevel {
  level: number;
  untilS: number;
}

function helperLogLevel(json: Record<string, unknown>): HelperLogLevel {
  return { level: num(json.level) || 3, untilS: num(json.until_s) };
}

export async function getHelperLogLevel(addr: string, opts?: RequestOptions): Promise<HelperLogLevel> {
  return helperLogLevel(obj(await request(`/api/ps4/log-level?addr=${q(addr)}`, opts)));
}

/** Sets the helper's log level; above 3 it ends after `untilS` seconds (at most a day). */
export async function setHelperLogLevel(
  addr: string,
  level: number,
  untilS?: number,
  opts?: RequestOptions,
): Promise<HelperLogLevel> {
  const json: Record<string, unknown> = { addr, level };
  if (untilS !== undefined) json.until_s = untilS;
  return helperLogLevel(obj(await request("/api/ps4/log-level", { method: "POST", json, ...opts })));
}

export interface ConsoleClock {
  /** Seconds the PS4 is ahead of this computer (negative: behind). */
  offsetS: number;
  /** More than 2 minutes off. */
  off: boolean;
}

/** The PS4's clock against this computer's. */
export async function getConsoleClock(addr: string, opts?: RequestOptions): Promise<ConsoleClock> {
  const json = obj(await request(`/api/ps4/time?addr=${q(addr)}`, opts));
  const offsetS = num(json.offset_s);
  return { offsetS, off: json.off === true || Math.abs(offsetS) > 120 };
}

/** Sets the PS4's clock to this computer's. */
export async function syncConsoleClock(addr: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/time/sync", { method: "POST", json: { addr }, ...opts });
}

// ---------------------------------------------------------------- Fan threshold

export interface FanThreshold {
  /** The engine's saved setting for this PS4 (null: none, the PS4 keeps its own). */
  saved: number | null;
  /** What the PS4's fan controller says now (null: it did not say). */
  ps4: number | null;
  min: number;
  max: number;
  /** The PS4's own threshold. */
  default: number;
}

const numOrNull = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);

export async function getFanThreshold(addr: string, opts?: RequestOptions): Promise<FanThreshold> {
  const json = obj(await request(`/api/ps4/fan?addr=${q(addr)}`, opts));
  return {
    saved: numOrNull(json.saved),
    ps4: numOrNull(json.ps4),
    min: numOrNull(json.min) ?? 60,
    max: numOrNull(json.max) ?? 79,
    default: numOrNull(json.default) ?? 79,
  };
}

/** Sets (and saves) the temperature at which the PS4's fan speeds up. */
export async function setFanThreshold(addr: string, celsius: number, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/fan", { method: "POST", json: { addr, celsius }, ...opts });
}

/** Back to the PS4's own threshold; nothing saved any more. */
export async function resetFanThreshold(addr: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/fan/default", { method: "POST", json: { addr }, ...opts });
}

// ---------------------------------------------------------------- Unpacking a .zip on the PS4

/** Unpacks a .zip already on the PS4 into `dest`, as a job on the PS4 (`listJobs` follows it). */
export async function extractZip(
  addr: string,
  path: string,
  dest: string,
  overwrite = false,
  opts?: RequestOptions,
): Promise<string> {
  const json = obj(await request("/api/ps4/fs/extract", { method: "POST", json: { addr, path, dest, overwrite }, timeoutMs: JOB_START_TIMEOUT_MS, ...opts }));
  const job = str(json, "job");
  if (!job) throw new EngineError("bad_response", "the engine did not answer a job");
  return job;
}

// ---------------------------------------------------------------- Console snapshots

/** A copy of files kept on the PS4 itself (Files › Snapshots). */
export interface Snapshot {
  tag: string;
  /** When it was made, in seconds. */
  timestamp: number;
  files: number;
  bytes: number;
  /** Some of what it was made from could not be copied (a helper before 14.0.3 does not say). */
  partial: boolean;
}

export interface SnapshotResult {
  files: number;
  bytes: number;
  /** Files that could not be copied, or put back. */
  missed: number;
}

/** A snapshot can be many GB: the request answers when the PS4 is done. */
const SNAPSHOT_TIMEOUT_MS = 12 * 3600_000;

const snapshotResult = (v: unknown): SnapshotResult => {
  const o = obj(v);
  return { files: num(o.files), bytes: num(o.bytes), missed: num(o.skipped) + num(o.failed) };
};

/** The newest first. */
export async function listSnapshots(addr: string, opts?: RequestOptions): Promise<Snapshot[]> {
  const json = obj(await request(`/api/ps4/backup/list?addr=${q(addr)}`, { timeoutMs: 60000, ...opts }));
  const list = Array.isArray(json.snapshots) ? json.snapshots : [];
  return list
    .map((v) => {
      const o = obj(v);
      return { tag: str(o, "tag") ?? "", timestamp: num(o.timestamp), files: num(o.files), bytes: num(o.bytes), partial: o.partial === true };
    })
    .filter((s) => s.tag !== "" && s.timestamp > 0)
    .sort((a, b) => b.timestamp - a.timestamp);
}

export async function makeSnapshot(addr: string, tag: string, path: string, opts?: RequestOptions): Promise<SnapshotResult> {
  return snapshotResult(
    await request("/api/ps4/backup/snapshot", { method: "POST", json: { addr, tag, path }, timeoutMs: SNAPSHOT_TIMEOUT_MS, ...opts }),
  );
}

export async function restoreSnapshot(addr: string, s: Pick<Snapshot, "tag" | "timestamp">, opts?: RequestOptions): Promise<SnapshotResult> {
  return snapshotResult(
    await request("/api/ps4/backup/restore", {
      method: "POST",
      json: { addr, tag: s.tag, timestamp: s.timestamp },
      timeoutMs: SNAPSHOT_TIMEOUT_MS,
      ...opts,
    }),
  );
}

export async function deleteSnapshot(addr: string, s: Pick<Snapshot, "tag" | "timestamp">, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/backup/delete", {
    method: "POST",
    json: { addr, tag: s.tag, timestamp: s.timestamp },
    timeoutMs: 120000,
    ...opts,
  });
}

// ---------------------------------------------------------------- Users and offline activation

export interface Ps4User {
  slot: number;
  userId: number;
  name: string;
  /** 16 hex digits, or null when the user has none. */
  accountId: string | null;
  activated: boolean;
}

export async function listUsers(addr: string, opts?: RequestOptions): Promise<Ps4User[]> {
  const json = obj(await request(`/api/ps4/users?addr=${q(addr)}`, opts));
  const list = Array.isArray(json.users) ? json.users : [];
  const out: Ps4User[] = [];
  for (const u of list) {
    const o = obj(u);
    if (typeof o.slot !== "number") continue;
    const state = obj(o.state);
    out.push({
      slot: o.slot,
      userId: num(o.user_id),
      name: typeof o.name === "string" ? o.name : "",
      accountId: typeof state.account_id === "string" && /^[0-9a-f]{16}$/i.test(state.account_id) && !/^0+$/.test(state.account_id) ? state.account_id : null,
      activated: o.activated === true,
    });
  }
  return out;
}

/** Offline activation of one user (a backup is kept first); the account id written. */
export async function activateUser(
  addr: string,
  slot: number,
  accountId?: string,
  replace = false,
  opts?: RequestOptions,
  userId?: number,
): Promise<{ accountId: string; backup: string }> {
  const json = obj(
    await request("/api/ps4/users/activate", {
      method: "POST",
      json: {
        addr,
        slot,
        ...(accountId ? { account_id: accountId } : {}),
        replace,
        // The user listed in that slot: the engine refuses when another one is there now.
        ...(userId ? { user_id: userId } : {}),
      },
      ...opts,
    }),
  );
  return { accountId: str(obj(json.after), "account_id") ?? "", backup: str(json, "backup") ?? "" };
}

export interface AccountBackup {
  name: string;
  slot: number;
  user: string;
  takenUnixMs: number;
  accountIdWritten: string;
  before: { accountId: string | null };
}

export async function listAccountBackups(addr: string, opts?: RequestOptions): Promise<AccountBackup[]> {
  const json = obj(await request(`/api/ps4/users/backups?addr=${q(addr)}`, opts));
  const list = Array.isArray(json.backups) ? json.backups : [];
  return list.map((v) => {
    const o = obj(v);
    return {
      name: str(o, "name") ?? "",
      slot: num(o.slot),
      user: typeof o.user === "string" ? o.user : "",
      takenUnixMs: num(o.taken_unix_ms),
      accountIdWritten: str(o, "account_id_written") ?? "",
      before: { accountId: str(obj(o.before), "account_id") ?? null },
    };
  }).filter((b) => b.name);
}

/** Puts back a user's account keys from a backup. */
export async function restoreAccountBackup(addr: string, backup: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/users/restore", { method: "POST", json: { addr, backup }, ...opts });
}

// ---------------------------------------------------------------- Console backup, missing games

export interface ConsoleBackupStatus {
  id: string;
  state: "running" | "done" | "failed" | "cancelled";
  step: string;
  files: number;
  bytes: number;
  /** Games whose saves were gone through, of how many (0 until they are listed). */
  gamesDone: number;
  games: number;
  folder: string;
  error?: string;
  /** What was left out, in the engine's words; the games of savesMissing are in it too. */
  skipped: string[];
  /** Games whose saves are not in the backup, by title ID. */
  savesMissing: string[];
}

function parseConsoleBackup(v: unknown): ConsoleBackupStatus {
  const o = obj(v);
  const state = o.state === "done" || o.state === "failed" || o.state === "cancelled" ? o.state : "running";
  return {
    id: str(o, "id") ?? "",
    state,
    step: str(o, "step") ?? "users",
    files: num(o.files),
    bytes: num(o.bytes),
    gamesDone: num(o.games_done),
    games: num(o.games),
    folder: str(o, "folder") ?? "",
    error: str(o, "error"),
    skipped: Array.isArray(o.skipped) ? o.skipped.filter((x): x is string => typeof x === "string") : [],
    savesMissing: Array.isArray(o.saves_missing) ? o.saves_missing.filter((x): x is string => typeof x === "string") : [],
  };
}

/** Starts a backup of the PS4 to this computer (read only on the PS4), into `dest` or else the
 *  app's own data folder. */
export async function startConsoleBackup(addr: string, dest?: string, opts?: RequestOptions): Promise<ConsoleBackupStatus> {
  return parseConsoleBackup(
    await request("/api/ps4/backup", { method: "POST", json: dest ? { addr, dest } : { addr }, ...opts }),
  );
}

export async function consoleBackupStatus(id: string, opts?: RequestOptions): Promise<ConsoleBackupStatus> {
  return parseConsoleBackup(await request(`/api/ps4/backup/${q(id)}`, opts));
}

export async function cancelConsoleBackup(id: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/ps4/backup/${q(id)}/cancel`, { method: "POST", ...opts });
}

export interface MissingGame {
  titleId: string;
  location: string;
}

/** Something broken or left over among a PS4's games. */
export interface HealthFinding {
  id: string;
  kind: "broken_entry" | "orphan_patch" | "orphan_addcont" | "leftover" | "missing_from_home";
  titleId: string;
  path: string;
  size: number;
  /** What the engine can do about it. */
  fix: "uninstall" | "uninstall_patch" | "delete" | null;
}

const HEALTH_KINDS = ["broken_entry", "orphan_patch", "orphan_addcont", "leftover", "missing_from_home"];
const HEALTH_FIXES = ["uninstall", "uninstall_patch", "delete"];

/** What is broken or left over among the PS4's games (read only). */
export async function scanGamesHealth(addr: string, opts?: RequestOptions): Promise<HealthFinding[]> {
  const json = obj(await request(`/api/ps4/health/scan?addr=${q(addr)}`, { timeoutMs: 60_000, ...opts }));
  // An answer that is not one must not read as "nothing found".
  if (!Array.isArray(json.findings)) throw new EngineError("bad_response", "the engine did not say what it found");
  return json.findings.map(obj).flatMap((o) => {
    const kind = str(o, "kind") ?? "";
    const id = str(o, "id") ?? "";
    if (!id || !HEALTH_KINDS.includes(kind)) return [];
    const fix = str(o, "fix") ?? "";
    return [
      {
        id,
        kind: kind as HealthFinding["kind"],
        titleId: str(o, "title_id") ?? "",
        path: str(o, "path") ?? "",
        size: num(o.size),
        fix: HEALTH_FIXES.includes(fix) ? (fix as HealthFinding["fix"]) : null,
      },
    ];
  });
}

/** Fixes findings by id (the engine scans again first): the ids it did not fix, with its reason. */
export async function fixGamesHealth(
  addr: string,
  ids: string[],
  opts?: RequestOptions,
): Promise<{ failed: Map<string, string>; jobs: string[] }> {
  const json = obj(await request("/api/ps4/health/fix", { method: "POST", json: { addr, ids }, timeoutMs: 120_000, ...opts }));
  const failed = new Map<string, string>(ids.map((id) => [id, "refused"]));
  const jobs: string[] = [];
  for (const r of (Array.isArray(json.results) ? json.results : []).map(obj)) {
    const id = str(r, "id") ?? "";
    const reason = str(r, "error");
    if (r.ok === true || reason === "not_found") failed.delete(id);
    else failed.set(id, reason ?? "refused");
    const job = str(r, "job");
    if (job) jobs.push(job);
  }
  return { failed, jobs };
}

/** A leftover file Health offers to delete. */
export interface JunkFile {
  /** The finding's id, what `fixGamesHealth` takes. */
  id: string;
  path: string;
  size: number;
}

/** The leftover files on the PS4 (unfinished uploads and writes in /data and /data/pkg, old
 *  speed-test files in the helper's folder): exactly what deleting them takes. */
export async function healthJunk(addr: string, opts?: RequestOptions): Promise<{ files: JunkFile[]; totalBytes: number }> {
  const json = obj(await request(`/api/ps4/health/junk?addr=${q(addr)}`, { timeoutMs: 60_000, ...opts }));
  if (!Array.isArray(json.findings)) throw new EngineError("bad_response", "the engine did not say what it found");
  const files = json.findings.map(obj).flatMap((o) => {
    const id = str(o, "id");
    const path = str(o, "path");
    return id && path && str(o, "fix") === "delete" ? [{ id, path, size: num(o.size) }] : [];
  });
  return { files, totalBytes: num(json.total_bytes) };
}

/** An install link this computer is serving to a PS4's installer. */
export interface ServedLink {
  id: string;
  name: string;
  url: string;
  size: number;
  /** Bytes sent (a part asked for again counts again). */
  sent: number;
  requests: number;
  idleS: number;
  src: string;
}

/** The install links this computer is serving (Stream & install), the most recently used first. */
export async function servedLinks(opts?: RequestOptions): Promise<ServedLink[]> {
  const json = obj(await request("/api/ps4/install/links", opts));
  return (Array.isArray(json.links) ? json.links : []).map(obj).flatMap((o) => {
    const id = str(o, "id");
    if (!id) return [];
    return [
      {
        id,
        name: str(o, "name") ?? "",
        url: str(o, "url") ?? "",
        size: num(o.size),
        sent: num(o.sent),
        requests: num(o.requests),
        idleS: num(o.idle_s),
        src: str(o, "src") ?? "",
      },
    ];
  });
}

/** Stops serving those links: a PS4 still downloading one stops getting it. */
export async function stopServedLinks(ids: string[], opts?: RequestOptions): Promise<number> {
  const json = obj(await request("/api/ps4/install/links/stop", { method: "POST", json: { ids }, ...opts }));
  return num(json.stopped);
}

/** What a .pkg on the PS4 says about itself, and the name each pattern gives it. */
export interface ConsolePackageNames {
  title: string;
  titleId: string;
  contentId: string;
  version: string;
  kind: string;
  names: { pattern: string; name?: string; error?: string }[];
}

export async function consolePackageNames(
  addr: string,
  path: string,
  patterns: string[],
  opts?: RequestOptions,
): Promise<ConsolePackageNames> {
  const json = obj(
    await request("/api/ps4/packages/names", { method: "POST", json: { addr, path, patterns }, timeoutMs: 60_000, ...opts }),
  );
  return {
    title: str(json, "title") ?? "",
    titleId: str(json, "title_id") ?? "",
    contentId: str(json, "content_id") ?? "",
    version: str(json, "version") ?? "",
    kind: str(json, "kind") ?? "",
    names: (Array.isArray(json.names) ? json.names : []).map(obj).map((o) => ({
      pattern: str(o, "pattern") ?? "",
      name: str(o, "name"),
      error: str(o, "error"),
    })),
  };
}

/** An install the engine ran: still on its way, or ended. */
export interface InstallRun {
  id: string;
  source: string;
  src: string;
  state: "running" | "done" | "failed";
  /** The step it is at, or ended at: "resolve", "deliver", "install" or "verify" (all of it is on
   *  the PS4, and the engine waits for the game to be there). */
  phase: string;
  titleId: string;
  type: string;
  patch: boolean;
  size: number;
  reason: string;
  error: string;
  ps4Code: string;
  startedAt: number;
  endedAt: number;
}

/** This PS4's installs, newest first, as the engine keeps them. */
export async function listInstallHistory(addr: string, opts?: RequestOptions): Promise<InstallRun[]> {
  const json = obj(await request(`/api/ps4/install/history?addr=${q(addr)}`, opts));
  return (Array.isArray(json.runs) ? json.runs : []).map(obj).flatMap((o) => {
    const state = str(o, "state") ?? "";
    if (state !== "running" && state !== "done" && state !== "failed") return [];
    return [
      {
        id: str(o, "id") ?? "",
        source: str(o, "source") ?? "",
        src: str(o, "src") ?? "",
        state,
        phase: str(o, "phase") ?? "",
        titleId: str(o, "title_id") ?? "",
        type: str(o, "kind") ?? "",
        patch: o.patch === true,
        size: num(o.size),
        reason: str(o, "reason") ?? "",
        error: str(o, "error") ?? "",
        ps4Code: str(o, "ps4_code") ?? "",
        startedAt: num(o.started_at_ms),
        endedAt: num(o.finished_at_ms),
      },
    ];
  });
}

/** What uploading a folder of the computer over one on the PS4 would change. */
export interface FolderDiff {
  toSend: { path: string; size: number; changed: boolean }[];
  same: number;
  onlyOnPs4: number;
  bytesToSend: number;
  /** A folder with too many files to compare all of. */
  truncated: boolean;
}

/** Compares the folder `src` (on the engine's computer) with `dest` on the PS4, by file size. */
export async function diffFolder(addr: string, src: string, dest: string, opts?: RequestOptions): Promise<FolderDiff> {
  const json = obj(await request("/api/ps4/fs/diff", { method: "POST", json: { addr, src, dest }, timeoutMs: 120_000, ...opts }));
  const files = (v: unknown, changed: boolean) =>
    (Array.isArray(v) ? v : []).map(obj).map((o) => ({ path: str(o, "path") ?? "", size: num(o.size), changed }));
  return {
    toSend: [...files(json.changed, true), ...files(json.new, false)],
    same: num(json.same),
    onlyOnPs4: Array.isArray(json.only_on_ps4) ? json.only_on_ps4.length : 0,
    bytesToSend: num(json.bytes_to_send),
    truncated: json.truncated === true,
  };
}

/** Installed games the home screen does not list (read only). */
export async function findMissingGames(addr: string, opts?: RequestOptions): Promise<MissingGame[]> {
  const json = obj(await request(`/api/ps4/games/missing?addr=${q(addr)}`, { timeoutMs: 60_000, ...opts }));
  const list = Array.isArray(json.missing) ? json.missing : [];
  return list
    .map((m) => {
      const o = obj(m);
      return { titleId: str(o, "title_id") ?? "", location: str(o, "location") ?? "internal" };
    })
    .filter((g) => g.titleId);
}
