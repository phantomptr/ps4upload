/**
 * Settings › This PS4 › Minion: pages made for the controller, opened in the PS4's own Internet
 * Browser.
 *
 * - On the PS4 itself (below, `/api/ps4/minion`): the helper serves them on port 9133, on by
 *   default, for the PS4's own browser only unless the owner lets other devices in.
 * - From this computer (`/api/settings/minion`): the engine's own pages, for what only the
 *   computer has (packages and game folders on it). Off by default; turning it on names the PS4
 *   that may open them.
 *
 * An agent cannot change either.
 */
import { ENGINE_URL, EngineError, LOCAL_ENGINE_URL } from "../api/engine";

export interface MinionSettings {
  enabled: boolean;
  /** The PS4 that may open the pages (an IP address). */
  console: string;
  /** The pages' language ("" for the PS4 browser's own). */
  lang: string;
  /** The game folders the pages offer packages from. */
  library: string[];
  /** What to type on the PS4, as the engine tells it; null while off or unknown. */
  url: string | null;
  /** The address file the PS4Upload Minion app reads on the PS4, as the engine last left it:
   *  `pending`, `written`, `removed` or `failed`; null before anything was tried. */
  appFile: MinionAppFile | null;
}

export interface MinionAppFile {
  state: "pending" | "written" | "removed" | "failed";
  /** What went wrong (the helper's words). */
  error?: string;
}

const APP_FILE_STATES: readonly string[] = ["pending", "written", "removed", "failed"];

function parseAppFile(v: unknown): MinionAppFile | null {
  const o = v && typeof v === "object" ? (v as Record<string, unknown>) : null;
  if (!o || typeof o.state !== "string" || !APP_FILE_STATES.includes(o.state)) return null;
  const f: MinionAppFile = { state: o.state as MinionAppFile["state"] };
  if (typeof o.error === "string" && o.error !== "") f.error = o.error;
  return f;
}

export function parseMinion(v: unknown): MinionSettings {
  const o = v && typeof v === "object" ? (v as Record<string, unknown>) : {};
  const strs = (x: unknown) => (Array.isArray(x) ? x.filter((s): s is string => typeof s === "string") : []);
  return {
    enabled: o.enabled === true,
    console: typeof o.console === "string" ? o.console : "",
    lang: typeof o.lang === "string" ? o.lang : "",
    library: strs(o.library),
    url: typeof o.url === "string" && o.url !== "" ? o.url : null,
    appFile: parseAppFile(o.app_file),
  };
}

/**
 * The address to type on the PS4. In the web UI the browser already reached the engine at a
 * network address, which the PS4 can use too; the desktop app's engine tells its own.
 */
export function minionAddress(s: MinionSettings, engineUrl: string = ENGINE_URL): string | null {
  if (!s.enabled) return null;
  if (engineUrl !== LOCAL_ENGINE_URL && /^https?:\/\//.test(engineUrl) && !isThisComputerOnly(engineUrl)) return `${engineUrl}/minion`;
  return s.url;
}

/** An address only this computer can open (localhost, 127.x.x.x, ::1): the web UI opened on the
 *  engine's own computer. The PS4 cannot use it, so the engine's network address is shown. */
function isThisComputerOnly(url: string): boolean {
  try {
    const h = new URL(url).hostname.toLowerCase();
    return h === "localhost" || h.endsWith(".localhost") || /^127\./.test(h) || h === "[::1]" || h === "::1";
  } catch {
    return false;
  }
}

async function call(method: "GET" | "PUT", body?: unknown, baseUrl = ENGINE_URL): Promise<MinionSettings> {
  return parseMinion(await request(`${baseUrl}/api/settings/minion`, method, body));
}

async function request(url: string, method: "GET" | "PUT", body?: unknown): Promise<unknown> {
  let res: Response;
  try {
    res = await fetch(url, {
      method,
      headers: body === undefined ? undefined : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch (e) {
    throw new EngineError("unreachable", e instanceof Error ? e.message : String(e));
  }
  const doc: unknown = await res.json().catch(() => null);
  if (!res.ok) {
    const o = (doc ?? {}) as { error?: unknown; reason?: unknown };
    throw new EngineError(
      "http",
      typeof o.error === "string" ? o.error : `HTTP ${res.status}`,
      res.status,
      typeof o.reason === "string" ? o.reason : undefined,
    );
  }
  return doc;
}

export function getMinion(baseUrl = ENGINE_URL): Promise<MinionSettings> {
  return call("GET", undefined, baseUrl);
}

export function setMinion(
  change: Partial<Pick<MinionSettings, "enabled" | "console" | "lang" | "library">>,
  baseUrl = ENGINE_URL,
): Promise<MinionSettings> {
  return call("PUT", change, baseUrl);
}

// ---------------------------------------------------------------------------------------------
// Minion on the PS4 itself: the helper serves the pages on port 9133 (`/api/ps4/minion`).

/** The PS4's own browser opens Minion here. */
export const PS4_MINION_URL = "http://127.0.0.1:9133/";

/** Minion on one PS4, as its helper tells it. `supported: false`: a helper from before it. */
export type Ps4Minion =
  | { supported: false }
  | {
      supported: true;
      /** The pages answer (on by default). */
      enabled: boolean;
      /** Other devices on the network may open them too (off by default). */
      lan: boolean;
      /** The pages' language ("" for the PS4 browser's own). */
      lang: string;
      port: number;
      /** The pages answer right now. */
      running: boolean;
      /** What the PS4's browser opens, and what other devices open (null while they may not). */
      urls: { ps4: string; lan: string | null };
    };

export type Ps4MinionChange = Partial<{ enabled: boolean; lan: boolean; lang: string }>;

export function parsePs4Minion(v: unknown): Ps4Minion {
  const o = v && typeof v === "object" ? (v as Record<string, unknown>) : {};
  if (o.supported !== true) return { supported: false };
  const urls = o.urls && typeof o.urls === "object" ? (o.urls as Record<string, unknown>) : {};
  const port = typeof o.port === "number" && o.port > 0 ? o.port : 9133;
  const lan = o.lan === true;
  return {
    supported: true,
    enabled: o.enabled === true,
    lan,
    lang: typeof o.lang === "string" ? o.lang : "",
    port,
    running: o.running === true,
    urls: {
      ps4: typeof urls.ps4 === "string" && urls.ps4 !== "" ? urls.ps4 : `http://127.0.0.1:${port}/`,
      lan: lan && typeof urls.lan === "string" && urls.lan !== "" ? urls.lan : null,
    },
  };
}

export async function getPs4Minion(addr: string, baseUrl = ENGINE_URL): Promise<Ps4Minion> {
  return parsePs4Minion(await request(`${baseUrl}/api/ps4/minion?addr=${encodeURIComponent(addr)}`, "GET"));
}

export async function setPs4Minion(addr: string, change: Ps4MinionChange, baseUrl = ENGINE_URL): Promise<Ps4Minion> {
  return parsePs4Minion(await request(`${baseUrl}/api/ps4/minion`, "PUT", { addr, ...change }));
}
