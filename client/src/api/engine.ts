/**
 * The engine's HTTP API (the `ps4upload-engine` the desktop app starts on 127.0.0.1:19123).
 * Every call goes through `request`, which turns each way a call can fail into an `EngineError`
 * with a `kind` the screens word for the user (`engineErrorKey`).
 */

export const ENGINE_URL = "http://127.0.0.1:19123";

const DEFAULT_TIMEOUT_MS = 8000;

export type EngineErrorKind = "unreachable" | "timeout" | "http" | "bad_response";

export class EngineError extends Error {
  readonly kind: EngineErrorKind;
  /** The HTTP status, for kind "http". */
  readonly status?: number;
  constructor(kind: EngineErrorKind, message: string, status?: number) {
    super(message);
    this.name = "EngineError";
    this.kind = kind;
    this.status = status;
  }
}

type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;

export interface RequestOptions {
  method?: "GET" | "POST";
  timeoutMs?: number;
  /** For tests. */
  fetchImpl?: FetchLike;
  baseUrl?: string;
}

/** The engine's own words for a failed call: `{ "error": "..." }`, `{ "message": "..." }`, or the
 *  plain text of the body. */
function errorText(body: string): string {
  const trimmed = body.trim();
  if (!trimmed) return "";
  try {
    const json: unknown = JSON.parse(trimmed);
    if (json && typeof json === "object") {
      const o = json as Record<string, unknown>;
      for (const k of ["error", "message", "detail"]) {
        if (typeof o[k] === "string" && o[k]) return o[k] as string;
      }
    }
  } catch {
    // Not JSON: the text itself.
  }
  return trimmed.slice(0, 300);
}

export async function request<T = unknown>(path: string, opts: RequestOptions = {}): Promise<T> {
  const fetchImpl: FetchLike = opts.fetchImpl ?? ((input, init) => fetch(input, init));
  const url = `${opts.baseUrl ?? ENGINE_URL}${path}`;
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, opts.timeoutMs ?? DEFAULT_TIMEOUT_MS);
  let res: Response;
  try {
    res = await fetchImpl(url, { method: opts.method ?? "GET", signal: controller.signal });
  } catch (e) {
    if (timedOut) throw new EngineError("timeout", `${path}: no answer in time`);
    throw new EngineError("unreachable", `${path}: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    clearTimeout(timer);
  }
  let body: string;
  try {
    body = await res.text();
  } catch (e) {
    throw new EngineError("bad_response", `${path}: ${e instanceof Error ? e.message : String(e)}`);
  }
  if (!res.ok) {
    throw new EngineError("http", errorText(body) || `HTTP ${res.status}`, res.status);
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

function str(o: Record<string, unknown>, ...keys: string[]): string | undefined {
  for (const k of keys) {
    const v = o[k];
    if (typeof v === "string" && v) return v;
    if (typeof v === "number") return String(v);
  }
  return undefined;
}

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}

export interface EngineVersion {
  version: string;
}

export async function getEngineVersion(opts?: RequestOptions): Promise<EngineVersion> {
  const json = obj(await request("/api/version", { timeoutMs: 3000, ...opts }));
  return { version: str(json, "version", "engine_version") ?? "" };
}

export interface ConsoleStatus {
  /** The helper answered. */
  helperUp: boolean;
  firmware?: string;
  model?: string;
  helperVersion?: string;
  /** The engine's text when the helper did not answer. */
  detail?: string;
}

export async function getConsoleStatus(addr: string, opts?: RequestOptions): Promise<ConsoleStatus> {
  const json = obj(await request(`/api/ps4/status?addr=${encodeURIComponent(addr)}`, opts));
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
    detail: str(json, "error", "message"),
  };
}

/** Send the helper to the PS4's payload loader. Long timeout: the loader can be slow to answer. */
export async function sendHelper(host: string, opts?: RequestOptions): Promise<void> {
  await request(`/api/payload/send?host=${encodeURIComponent(host)}`, {
    method: "POST",
    timeoutMs: 30000,
    ...opts,
  });
}

export interface FoundConsole {
  addr: string;
  name?: string;
}

/** Look for PS4s on the local network. */
export async function discoverConsoles(opts?: RequestOptions): Promise<FoundConsole[]> {
  const json = await request("/api/consoles/discover", { timeoutMs: 20000, ...opts });
  const list = Array.isArray(json)
    ? json
    : Array.isArray(obj(json).consoles)
      ? (obj(json).consoles as unknown[])
      : [];
  const out: FoundConsole[] = [];
  for (const item of list) {
    if (typeof item === "string") {
      if (!out.some((c) => c.addr === item)) out.push({ addr: item });
      continue;
    }
    const o = obj(item);
    const addr = str(o, "addr", "host", "ip", "address");
    if (!addr || out.some((c) => c.addr === addr)) continue;
    out.push({ addr, name: str(o, "name", "host_name", "hostname") });
  }
  return out;
}
