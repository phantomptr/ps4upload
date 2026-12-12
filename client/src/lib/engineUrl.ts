// Settings › App › Engine: the desktop app pointed at an engine elsewhere (another computer, the
// Docker web app) instead of its own. Kept on this device; the app reloads to use it (api/engine.ts
// reads it once, at start).
//
// Only the desktop app has the setting. The phone apps reach the engine inside them with their own
// commands (and Android lets a page use plain http only to this device), and a web page is its
// engine's own.

import { isMobile } from "./platform";
import { safeGetItem, safeRemoveItem, safeSetItem } from "./safeStorage";
import { isTauriEnv } from "./tauriEnv";

export const ENGINE_URL_KEY = "ps4upload.engineUrl.v1";

/** The engine's usual port, for an address typed without one. */
const DEFAULT_PORT = "19310";

/** Trim and drop a trailing slash. A bare address gets what it left out: `192.168.1.10` is
 *  `http://192.168.1.10:19310`, `nas.local:8080` is `http://nas.local:8080`. A full URL says what
 *  it means. "" stays "" (this device's own engine). */
export function normalizeEngineUrl(raw: string): string {
  const v = raw.trim().replace(/\/+$/, "");
  if (!v) return "";
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(v)) return v;
  const hostEnd = v.search(/[/?#]/);
  const authority = hostEnd < 0 ? v : v.slice(0, hostEnd);
  // A bare IPv6 address has several colons and no brackets; its last group is not a port.
  const bareV6 = !authority.startsWith("[") && authority.split(":").length > 2;
  const hasPort = !bareV6 && /:\d+$/.test(authority);
  const bracketed = bareV6 ? `[${authority}]` : authority;
  const rest = hostEnd < 0 ? "" : v.slice(hostEnd);
  return `http://${bracketed}${hasPort ? "" : `:${DEFAULT_PORT}`}${rest}`;
}

/** Whether a typed address can be used: empty (this device's own), or http(s) with a host. */
export function engineUrlIsValid(raw: string): boolean {
  const v = normalizeEngineUrl(raw);
  if (!v) return true;
  try {
    const u = new URL(v);
    return (u.protocol === "http:" || u.protocol === "https:") && !!u.hostname;
  } catch {
    return false;
  }
}

/** Whether this app may point at an engine elsewhere: the desktop app only. */
export function engineUrlSettable(): boolean {
  return isTauriEnv() && !isMobile();
}

/** The engine elsewhere the person chose, or "" for this device's own. */
export function savedEngineUrl(): string {
  if (!engineUrlSettable()) return "";
  const v = normalizeEngineUrl(safeGetItem(ENGINE_URL_KEY) ?? "");
  return v && engineUrlIsValid(v) ? v : "";
}

/** Keeps the choice ("" goes back to this device's own). The app reloads to use it. */
export function saveEngineUrl(raw: string): void {
  const v = normalizeEngineUrl(raw);
  if (v) safeSetItem(ENGINE_URL_KEY, v);
  else safeRemoveItem(ENGINE_URL_KEY);
}
