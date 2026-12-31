// "Put this PS4 on Tailscale": the console's own tailnet node (engine /api/ps4/tailnet,
// the helper method `tailnet`), and this device's own (engine /api/tailnet).

import { EngineError, request } from "./engine";
import { checkConsoleAddress } from "../lib/consoleAddress";

/** The console's address alone, as the engine keys it (a `:port` taken off). */
export function bareHost(addr: string): string {
  const a = addr.trim();
  const check = checkConsoleAddress(a);
  const host = check.ok ? check.addr : a;
  return /^[^:]+:\d+$/.test(host) ? host.slice(0, host.lastIndexOf(":")) : host;
}

export type TailnetState =
  | "off"
  | "connecting"
  | "needs-login"
  | "wait-approval"
  | "running"
  | "paused"
  | "backoff"
  | "signed-out"
  | "stopped";

export interface TailnetPeer {
  name: string;
  ip: string;
  online: boolean;
  /** "direct" | "relayed" | "idle" */
  path: string;
  /** "ip:port" when direct */
  direct: string;
  derp_region: number;
  /** -1 when unknown */
  latency_ms: number;
  last_rx_ms: number;
}

export interface TailnetStatus {
  ok: boolean;
  enabled: boolean;
  /** A pause the PS4 couldn't take yet (off or not answering): the engine keeps it and sends it
   *  the next time the PS4 answers. Only in the answer to that pause. */
  pause_pending?: boolean;
  state: TailnetState;
  login_url: string;
  control_url: string;
  hostname: string;
  ip: string;
  name: string;
  home_derp: number;
  derp_connected: boolean;
  home_latency_ms: number;
  udp_port: number;
  endpoints: string[];
  key_expiry: number;
  warning: string;
  error: string;
  serving: { udp_flows: number; tcp_conns: number };
  peers: TailnetPeer[];
  /** Has a sign-in kept on the PS4 (off is then a pause). Absent from an older helper. */
  signed_in?: boolean;
  /** Who may reach the PS4 over Tailscale: "listed" (only `allow`) or "all". Absent from an older
   *  helper (which lets every device of the tailnet in). */
  allow_mode?: "listed" | "all";
  /** The allowed devices' Tailscale addresses, comma-separated. */
  allow?: string;
  /** Devices the list turned away lately, newest first (empty while every device is let in).
   *  Absent from an older helper. */
  blocked_recent?: TailnetBlocked[];
  /** "Also reach these ports on the PS4 over Tailscale". Absent from an older helper. */
  extra_ports?: TailnetExtraPorts;
  /** "Extra public address". Absent from an older helper. */
  extra_endpoints?: TailnetExtraEndpoints;
}

/** Addresses on a server the user controls whose UDP port they forward to this PS4's Tailscale
 *  port (`udp_port`), announced as more ways to reach it directly. None by default. */
export interface TailnetExtraEndpoints {
  /** "203.0.113.5:40000,…" ("" none). */
  list: string;
  /** How many the PS4 takes. */
  max: number;
  /** Times a device first reached the PS4 from an address it never announced while one was set
   *  (what a forwarder looks like), since the PS4's Tailscale started. */
  hits: number;
}

/** More TCP ports reachable over Tailscale (off by default), and how they have been used since
 *  the PS4's Tailscale started. */
export interface TailnetExtraPorts {
  on: boolean;
  /** Every TCP port. */
  all: boolean;
  /** Ports and ranges, "2121,8084,2122-2130" ("" none). */
  list: string;
  /** The FTP passive helper for port 2121 (which also turns that port on). */
  ftp: boolean;
  /** Connections open now. */
  active: number;
  /** Connections accepted. */
  total: number;
  /** New connections answered with a reset: port not on, nothing listening there, too many. */
  refused: number;
}

/** A device that tried to reach the PS4 over Tailscale and was not on its list. */
export interface TailnetBlocked {
  ip: string;
  /** Its name in Tailscale ("" when the PS4 has no name for it). */
  name: string;
  port: number;
  proto: "tcp" | "udp";
  count: number;
  /** Unix seconds. */
  first: number;
  last: number;
}

/** The helper predates Tailscale support (the engine answers 501 `unsupported`). */
export class TailnetUnsupportedError extends Error {
  constructor() {
    super("unsupported");
    this.name = "TailnetUnsupportedError";
  }
}

async function call(path: string, json?: unknown): Promise<TailnetStatus> {
  try {
    const st = await request<TailnetStatus | null>(path, { timeoutMs: 25_000, quiet: json === undefined, ...(json === undefined ? {} : { method: "POST", json }) });
    // The device lists go through `peers` as it comes: without one, the window went down with them.
    return { ...st, peers: Array.isArray(st?.peers) ? st.peers : [] } as TailnetStatus;
  } catch (e) {
    if (e instanceof EngineError && (e.reason === "unsupported" || e.status === 501 || e.status === 404)) throw new TailnetUnsupportedError();
    throw e;
  }
}

export function tailnetStatus(host: string): Promise<TailnetStatus> {
  return call(`/api/ps4/tailnet?addr=${encodeURIComponent(bareHost(host))}`);
}

export interface TailnetEnable {
  control_url?: string;
  hostname?: string;
  authkey?: string;
  /** op "allow": "listed" or "all", and the list ("100.a.b.c,100.d.e.f"). */
  allow_mode?: "listed" | "all";
  allow?: string;
  /** op "allow_add": one device's Tailscale address. */
  ip?: string;
  /** op "ports": any of the three; an absent one keeps what the PS4 has saved. */
  extra_ports?: string;
  all_ports?: boolean;
  ftp_pasv?: boolean;
  /** op "endpoints": the whole list ("" none). */
  extra_endpoints?: string;
}

export type TailnetConsoleOp =
  | "enable"
  | "disable"
  | "logout"
  | "rename"
  | "renew"
  | "allow"
  | "allow_add"
  | "blocked_ignore"
  | "ports"
  | "endpoints";

export function tailnetOp(host: string, op: TailnetConsoleOp, opts: TailnetEnable = {}): Promise<TailnetStatus> {
  return call("/api/ps4/tailnet", { addr: bareHost(host), op, ...opts });
}

/** Days until the node key expires, when that is within a week (Tailscale's default is 180
 *  days, Headscale's none); null otherwise. */
export function expiryDays(keyExpiry: number, nowS = Date.now() / 1000): number | null {
  if (!keyExpiry || keyExpiry <= 0) return null;
  const left = keyExpiry - nowS;
  if (left > 7 * 86400) return null;
  return Math.max(0, Math.round(left / 86400));
}

// ---- this device's own node (Settings › Tailscale; engine /api/tailnet) ----

export interface AppTailnetConsole {
  host: string;
  ip: string;
  name: string;
  /** "lan" | "direct" | "relayed" | "system" */
  via: string;
  latency_ms: number;
  /** When "Try Tailscale now" last reached it through Tailscale (unix ms; 0 or absent: never). */
  tested_at?: number;
}

/** The system's own Tailscale app on this device, as the engine sees it. */
export interface SystemTailscale {
  detected: boolean;
  ip: string;
  iface: string;
  /** "" not asked yet, "system" use it, "own" sign PS4Upload in itself. */
  choice: "" | "system" | "own";
}

export interface AppTailnetStatus {
  ok: boolean;
  enabled: boolean;
  state: TailnetState;
  login_url: string;
  ip: string;
  name: string;
  control_url: string;
  hostname: string;
  home_derp: number;
  derp_connected: boolean;
  home_latency_ms: number;
  key_expiry: number;
  error: string;
  /** Something to know while it runs (the key expires soon); absent from an older engine. */
  warning?: string;
  /** Has a sign-in kept on this device: off is then a pause. Absent from an older engine. */
  signed_in?: boolean;
  peers: TailnetPeer[];
  consoles: AppTailnetConsole[];
  /** This device's own name + "-ps4u": the name asked for when none is set. */
  default_hostname?: string;
  /** Tailscale gave another name (the asked one was taken): that name, else null. */
  renamed_to?: string | null;
  /** How this device is on Tailscale: "builtin", "system" or "none". */
  backend?: "builtin" | "system" | "none";
  system?: SystemTailscale;
}

export function appTailnetStatus(): Promise<AppTailnetStatus> {
  return call("/api/tailnet") as unknown as Promise<AppTailnetStatus>;
}

export type AppTailnetOp = "enable" | "disable" | "logout" | "rename" | "renew" | "system_choice" | "remember" | "forget" | "test_path";

export interface AppTailnetOpts extends TailnetEnable {
  /** op "system_choice". */
  choice?: "system" | "own";
  /** op "test_path": the console, and how long (0 ends it). op "remember" (with `ip`) and
   *  "forget": the console. */
  host?: string;
  name?: string;
  secs?: number;
}

export function appTailnetOp(op: AppTailnetOp, opts: AppTailnetOpts = {}): Promise<AppTailnetStatus> {
  return call("/api/tailnet", { op, ...opts }) as unknown as Promise<AppTailnetStatus>;
}

export interface TailnetVia {
  /** "lan" | "direct" | "relayed" | "system" */
  via: string;
  latency_ms: number;
}

/** Should the app ask "use the system's Tailscale app or sign PS4Upload in?": the app is there,
 *  PS4Upload's own Tailscale is not set up, and the user has not answered. */
export function shouldAskSystemChoice(st: AppTailnetStatus | null): boolean {
  if (!st?.system?.detected) return false;
  if (st.system.choice) return false;
  return !st.enabled && !st.signed_in;
}

/** The comma-separated allow-list as addresses. */
export function allowList(st: Pick<TailnetStatus, "allow"> | null | undefined): string[] {
  return (st?.allow ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

/** PS4Upload's own ports on the console that are never shared over Tailscale (the helper refuses
 *  them too). */
export const EXTRA_PORTS_RESERVED = [9131, 9132, 9133, 9134];
const EXTRA_ENTRIES_MAX = 32;
const EXTRA_PORTS_MAX = 1024;

export type ParsedPorts =
  | { ok: true; list: string }
  | { ok: false; err: "bad" | "reserved" | "too_many"; port?: number };

/** "2121, 8084 744,2122-2130" as the helper saves it ("2121,8084,744,2122-2130"), or why it is
 *  refused: not a port or a range, one of PS4Upload's own ports alone, or too many (more than 32
 *  entries or 1024 ports: "All TCP ports" is for that). */
export function parseExtraPorts(text: string): ParsedPorts {
  const out: [number, number][] = [];
  let total = 0;
  const num = (s: string) => (/^\d{1,5}$/.test(s) ? Number(s) : NaN);
  for (const item of text.split(/[\s,]+/).filter(Boolean)) {
    const parts = item.split("-");
    if (parts.length > 2) return { ok: false, err: "bad" };
    const lo = num(parts[0]);
    const hi = parts.length === 2 ? num(parts[1]) : lo;
    if (!(lo >= 1 && hi <= 65535 && hi >= lo)) return { ok: false, err: "bad" };
    if (lo === hi && EXTRA_PORTS_RESERVED.includes(lo)) return { ok: false, err: "reserved", port: lo };
    if (out.some(([a, b]) => a === lo && b === hi)) continue;
    total += hi - lo + 1;
    if (out.length >= EXTRA_ENTRIES_MAX || total > EXTRA_PORTS_MAX) return { ok: false, err: "too_many" };
    out.push([lo, hi]);
  }
  return { ok: true, list: out.map(([a, b]) => (a === b ? `${a}` : `${a}-${b}`)).join(",") };
}

export const EXTRA_ENDPOINTS_MAX = 4;

export type ParsedEndpoints =
  | { ok: true; list: string }
  | { ok: false; err: "bad" | "ipv6" | "not_public" | "too_many"; item?: string };

/** An IPv4 no device on the internet can reach (private, Tailscale/CGNAT, loopback, link-local,
 *  multicast and up). */
function notPublic(o: number[]): boolean {
  const [a, b] = o;
  return (
    a === 0 ||
    a === 10 ||
    a === 127 ||
    a >= 224 ||
    (a === 100 && (b & 0xc0) === 64) ||
    (a === 169 && b === 254) ||
    (a === 172 && (b & 0xf0) === 16) ||
    (a === 192 && b === 168)
  );
}

/** "203.0.113.5:40000, 198.51.100.7:1" as the PS4 saves it ("203.0.113.5:40000,198.51.100.7:1"),
 *  or why it is refused: not an IPv4 address with a port (names are not looked up: the PS4 has no
 *  DNS), IPv6, not a public address, or more than 4. The helper checks the same. */
export function parseExtraEndpoints(text: string): ParsedEndpoints {
  const out: string[] = [];
  for (const item of text.split(/[\s,]+/).filter(Boolean)) {
    if (item.startsWith("[") || (item.split(":").length > 2 && /^[0-9a-fA-F:.]+$/.test(item))) return { ok: false, err: "ipv6", item };
    const m = /^(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2}):([1-9]\d{0,4})$/.exec(item);
    if (!m) return { ok: false, err: "bad", item };
    const o = m.slice(1, 5).map(Number);
    const port = Number(m[5]);
    if (o.some((x) => x > 255) || port < 1 || port > 65535) return { ok: false, err: "bad", item };
    if (notPublic(o)) return { ok: false, err: "not_public", item };
    const norm = `${o.join(".")}:${port}`;
    if (out.includes(norm)) continue;
    if (out.length >= EXTRA_ENDPOINTS_MAX) return { ok: false, err: "too_many" };
    out.push(norm);
  }
  return { ok: true, list: out.join(",") };
}

/** The list with `ip` ticked on or off. */
export function toggleAllowed(list: string[], ip: string, on: boolean): string[] {
  const rest = list.filter((x) => x !== ip);
  return on ? [...rest, ip] : rest;
}

// ---- problems, in words (Settings › Tailscale and the console's Tailscale panel) ----

/** One thing wrong, as a translation key, its English, and what it says (`why`: the server's own
 *  words for a refused sign-in). `bad` is an error; otherwise a warning. */
export interface TailnetProblem {
  key: string;
  fallback: string;
  vars?: Record<string, string | number>;
  bad: boolean;
}

/** Waiting this long to connect or for the sign-in is no longer normal: say so. */
export const TAILNET_SLOW_MS = 60_000;

/** The core's words for a network failure (tailnet/src/tailnet.c tn_strerror). */
const UNREACHABLE = /^(connection error|timeout|TLS error|DNS lookup failed|unexpected HTTP status|protocol error)( \(errno -?\d+\))?$/i;

/**
 * What to tell the user about a node, from the engine's or helper's `state`, `error` and `warning`,
 * instead of a spinner that never ends: a refused sign-in, a node signed out (key expired or
 * removed), a control server out of reach, a key expired or expiring, and a sign-in pending longer
 * than {@link TAILNET_SLOW_MS} (`pendingMs`: how long it has been connecting or waiting for the
 * sign-in). Approval needed has its own line already ("wait-approval").
 */
export function tailnetProblems(
  st: { state: TailnetState; error?: string; warning?: string; key_expiry?: number },
  pendingMs: number,
): TailnetProblem[] {
  const out: TailnetProblem[] = [];
  const error = (st.error ?? "").trim();
  const warning = (st.warning ?? "").trim();
  if (st.state === "signed-out" || /signed out at control/i.test(error)) {
    out.push({
      key: "tn_err_signed_out",
      fallback: "Signed out of the tailnet: its key expired or the device was removed. Use Renew to sign in again.",
      bad: true,
    });
  } else if (error && st.state !== "running") {
    if (UNREACHABLE.test(error)) {
      out.push({
        key: "tn_err_unreachable",
        fallback: "Can't reach the Tailscale server. Check the internet connection; it keeps trying.",
        bad: true,
      });
    } else if (/^(control refused registration|authentication failed)$/i.test(error)) {
      out.push({ key: "tn_err_refused", fallback: "Tailscale refused the sign-in.", bad: true });
    } else {
      out.push({
        key: "tn_err_refused_why",
        fallback: "Tailscale refused the sign-in: {why}",
        vars: { why: error },
        bad: true,
      });
    }
  }
  if (/expired/i.test(warning)) {
    out.push({ key: "tn_warn_expired", fallback: "The Tailscale key has expired. Use Renew to sign in again; the address and name stay.", bad: true });
  } else if (/expires/i.test(warning) && expiryDays(st.key_expiry ?? 0) === null) {
    // (Within a week the days are said already, from key_expiry.)
    out.push({
      key: "tn_warn_expiring",
      fallback: "The Tailscale key expires soon. Use Renew to sign in again; the address and name stay.",
      bad: false,
    });
  }
  if ((st.state === "connecting" || st.state === "needs-login") && pendingMs >= TAILNET_SLOW_MS && !out.some((p) => p.bad)) {
    out.push({
      key: "tn_slow",
      fallback:
        "Still not connected after a minute. If you finished signing in, check that your tailnet admin approved the device, or turn Tailscale off and on again.",
      bad: false,
    });
  }
  return out;
}

/** Is the path a Tailscale one? */
export function viaIsTailnet(via: string): boolean {
  return via === "direct" || via === "relayed" || via === "system";
}

/** How the engine reaches this console right now. */
export async function tailnetVia(host: string): Promise<TailnetVia> {
  try {
    return await request<TailnetVia>(`/api/tailnet/via?addr=${encodeURIComponent(bareHost(host))}`, { timeoutMs: 10_000, quiet: true });
  } catch {
    return { via: "lan", latency_ms: -1 };
  }
}

// ---- the Connection check by path (engine /api/tailnet/check) ----

/** One port checked on one path. */
export interface PathCheck {
  port: number;
  open: boolean;
  error: string | null;
}

/** What answered on the home network, and, when nothing did and the PS4 has a Tailscale address,
 *  over Tailscale; plus this device's own Tailscale. */
export interface TailnetCheck {
  home: PathCheck[];
  /** Only when nothing answered at home and the PS4 has a Tailscale address. */
  tailnet: { backend: "builtin" | "system"; ip: string; online: boolean | null; checks: PathCheck[] } | null;
  tailnet_ip: string | null;
  /** Why Tailscale was not tried when home did not answer: no address known for the PS4 here, or
   *  this device is not on Tailscale (null: it was tried, or home answered). */
  tailnet_not_tried?: "no_address" | "device_off" | null;
  /** The path that answered: "lan", "builtin", "system", or "none". */
  used: "lan" | "builtin" | "system" | "none";
  device: {
    backend: "builtin" | "system" | "none";
    enabled: boolean;
    signed_in: boolean;
    state: TailnetState;
    system_detected: boolean;
  };
}

/** The check by path; null from an engine without it (or one that is away). */
export async function tailnetCheck(host: string): Promise<TailnetCheck | null> {
  try {
    const body = await request<TailnetCheck>(`/api/tailnet/check?addr=${encodeURIComponent(bareHost(host))}`, {
      timeoutMs: 20_000,
      quiet: true,
    });
    return Array.isArray(body?.home) ? body : null;
  } catch {
    return null;
  }
}

/** This device's Tailscale in one word, for the Connection check: the built-in node on, paused
 *  or signed out, the system's Tailscale app, or nothing. */
export function deviceTailscale(
  d: TailnetCheck["device"] | null | undefined,
): "builtin-on" | "builtin-connecting" | "builtin-paused" | "system" | "signed-out" | "none" {
  if (!d) return "none";
  if (d.backend === "builtin") return d.state === "running" ? "builtin-on" : "builtin-connecting";
  if (d.backend === "system") return "system";
  if (d.signed_in) return "builtin-paused";
  return d.system_detected ? "system" : "signed-out";
}

// ---- PS4s found on the Tailscale network (engine /api/tailnet/consoles) ----

/** A PS4Upload console on this device's Tailscale network, met at home or not. */
export interface FoundConsole {
  /** Its tailnet name without "-ps4u". */
  name: string;
  tailnet_name: string;
  tailnet_ip: string;
  /** Its home address, when this device knows one. */
  lan_host: string | null;
  /** Its helper answered over Tailscale. */
  reachable: boolean;
  /** "ps4" when its helper answered as a PS4 (or its Tailscale says it is one), "device" for a
   *  phone or computer, "unknown" otherwise. */
  kind: "ps4" | "device" | "unknown";
}

/** The PS4s on the Tailscale network (the engine keeps the last minute's look). */
export async function tailnetConsoles(): Promise<FoundConsole[]> {
  const r = await request<{ consoles?: FoundConsole[] } | null>("/api/tailnet/consoles", { timeoutMs: 30_000, quiet: true });
  return Array.isArray(r?.consoles) ? r.consoles : [];
}

/** The found PS4s to offer: ones that are a PS4, or may be one (a name is no proof: the app on a
 *  phone or computer is named the same way), and are not on the list under either address. */
export function toOffer(found: readonly FoundConsole[], saved: readonly string[]): FoundConsole[] {
  const have = new Set(saved.map(bareHost));
  return found.filter((c) => c.kind === "ps4" && !have.has(c.tailnet_ip) && !(c.lan_host && have.has(bareHost(c.lan_host))));
}
