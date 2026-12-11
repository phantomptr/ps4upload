/**
 * Settings › Minion: pages made for the controller that the engine serves to the PS4's own
 * Internet Browser. Off by default; turning it on names the PS4 that may open them. The engine
 * keeps the switch (`/api/settings/minion`), and an agent cannot change it.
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
  let res: Response;
  try {
    res = await fetch(`${baseUrl}/api/settings/minion`, {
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
  return parseMinion(doc);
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
