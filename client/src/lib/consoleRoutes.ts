// Where a switch of console lands. The page on show stays, now about the other PS4: picking one says
// "this, but there" (14.0.0). Settings can bring back the way before that: the page last used with
// that PS4, as browser tabs do. Kept on this device (not a shared setting): it is about this window.
// Keyed by the console's address, at most a few dozen consoles.

import { safeGetItem, safeSetItem } from "./safeStorage";

const KEY = "ps4upload.console_routes.v1";
/** Play's last tab (screens/Play). */
export const PLAY_TAB_KEY = "ps4upload.play.tab";
/** "Share your screen with a friend": Play › Rooms › Your room. */
export const SHARE_SCREEN_ROUTE = "/play?mode=together";
/** Play › Set up on the way to it: it ends with the way back there. */
export const SETUP_FOR_SHARING = "/play/setup?for=share";
const MAX = 32;

/** "stay": the page on show stays. "last": back to the page last used with that PS4. */
export type SwitchMode = "stay" | "last";
const MODE_KEY = "ps4upload.console_switch";
export function switchMode(): SwitchMode {
  return safeGetItem(MODE_KEY) === "last" ? "last" : "stay";
}
export function setSwitchMode(mode: SwitchMode): void {
  safeSetItem(MODE_KEY, mode);
}

/** What of an address is about the view, not about one PS4's things: these go along. A game to
 *  start, a folder or a file named in it belongs to the PS4 it was opened for. (`topic`, `item` and
 *  `q` are Help's and the payload list's: what is open and searched there.) */
const VIEW_PARAMS = ["tab", "view", "mode", "panel", "topic", "item", "q"];

/** The address to go to when the console changes while `route` is on show, or null to leave it.
 *  `remembered` is where that console was left. */
export function routeAfterSwitch(route: string, remembered: string | null, mode: SwitchMode = switchMode()): string | null {
  if (staysOnConsoleSwitch(route)) return null;
  // (Never used here: there is no page to go back to, so this one stays.)
  if (mode === "last" && remembered) return remembered === route ? null : remembered;
  const split = (r: string) => {
    const q = r.indexOf("?");
    const all = new URLSearchParams(q < 0 ? "" : r.slice(q + 1));
    const view = new URLSearchParams();
    for (const k of VIEW_PARAMS) if (all.has(k)) view.set(k, all.get(k)!);
    return { path: q < 0 ? r : r.slice(0, q), view: view.toString(), own: [...all.keys()].some((k) => !VIEW_PARAMS.includes(k)) };
  };
  const here = split(route);
  // The same page and view was used there before: with its own folder and picks.
  if (remembered) {
    const there = split(remembered);
    if (there.path === here.path && there.view === here.view) return remembered === route ? null : remembered;
  }
  if (!here.own) return null;
  return here.view ? `${here.path}?${here.view}` : here.path;
}

type Routes = Record<string, { route: string; at: number }>;

function load(): Routes {
  try {
    const v = JSON.parse(safeGetItem(KEY) ?? "{}") as unknown;
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Routes) : {};
  } catch {
    return {};
  }
}

/** Remembers `route` (path and query) as where `addr` was left. */
export function rememberRoute(addr: string, route: string, now = Date.now()): void {
  if (!addr) return;
  const routes = load();
  routes[addr] = { route, at: now };
  // Oldest first out, so a long list of consoles that come and go stays small.
  const kept = Object.entries(routes)
    .sort((a, b) => b[1].at - a[1].at)
    .slice(0, MAX);
  safeSetItem(KEY, JSON.stringify(Object.fromEntries(kept)));
}

/** The console was taken off the list: added again, it starts where any new one does. */
export function forgetRoute(addr: string): void {
  const { [addr]: had, ...rest } = load();
  if (had) safeSetItem(KEY, JSON.stringify(rest));
}

/** Where `addr` was left, or null the first time it is used here. */
export function recallRoute(addr: string): string | null {
  if (!addr) return null;
  const r = load()[addr]?.route;
  return typeof r === "string" && r.startsWith("/") ? r : null;
}

/** Whether a switch of console keeps the screen on show with its whole address, whatever Settings
 *  says: Connection's consoles list shows the PS4 picked, so picking another one there is how its
 *  card is opened. The same for Settings › This PS4 and Play › Another device, which have no console
 *  picker of their own. The first-run steps and TV mode's home stay too, and the controller page a
 *  phone opened from a code: its address is its link to that computer. */
export function staysOnConsoleSwitch(route: string): boolean {
  const q = route.indexOf("?");
  const path = q < 0 ? route : route.slice(0, q);
  if (path === "/first-run" || path === "/tv" || path === "/play/pad") return true;
  const params = new URLSearchParams(q < 0 ? "" : route.slice(q + 1));
  const tab = params.get("tab");
  if (path === "/settings") return tab === "ps4";
  // (With more in the address, a game to start say, it is about the console it was opened for.)
  if (path === "/play") {
    params.delete("mode");
    const mode = new URLSearchParams(q < 0 ? "" : route.slice(q + 1)).get("mode") ?? safeGetItem(PLAY_TAB_KEY);
    return params.toString() === "" && mode === "device";
  }
  if (path !== "/connection") return false;
  return tab !== "devices" && tab !== "health";
}
