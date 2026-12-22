// What the app was opened with: a ps4upload:// link (a web page's "Open in PS4Upload", a
// shortcut) or a .pkg file ("Open with PS4Upload", a double-click). The app keeps them
// (src-tauri open_links.rs, opened_files.rs) until the page takes them; this decides what each one
// opens. Nothing is installed from a link or a file by itself: a package lands on Upload & Install's
// checks, and the person starts it there.

import { ALL_NAV_ITEMS, HELP_ITEMS, NAV_MOVED } from "../layout/navItems";
import { isShareLink } from "../api/share";
import { parseInvite } from "./consoleInvite";
import { isPackageLink } from "./install";
import { joinLinkFromAppLink } from "./joinProtocol";
import { parsePadLink, type PadLink } from "./padLink";

export interface LinkTarget {
  /** The screen to open (path and query). */
  route: string;
  /** Packages (http(s) links of a .pkg) for Install's checks. */
  packages: string[];
}

/** Screens a link may name: the app's own, by their first part (`games`, `send`, `faq`), and the
 *  names they had before (`install`, `users`), which App.tsx sends on. */
const SCREENS = new Set(
  [...[...ALL_NAV_ITEMS, ...HELP_ITEMS].map((i) => i.to), ...Object.keys(NAV_MOVED)].map(
    (to) => to.split("?")[0].split("/")[1],
  ),
);

/** One path part: letters, digits, `-` and `_` (a title ID, a screen name). */
const PART = /^[A-Za-z0-9_-]{1,64}$/;

/** What a `ps4upload://` link opens, or null when it is not one of ours or names nothing the
 *  app has. `ps4upload://install?url=<a .pkg link>` opens Upload & Install with that package's checks;
 *  `ps4upload://games/CUSA00001` opens that game's page; `ps4upload://settings?tab=app` opens
 *  Settings on that tab; `ps4upload://receive?link=<a friend's Share link>` opens Share with it;
 *  `ps4upload://join?link=<a friend's Play Room invite>` opens Play with it. */
export function linkTarget(link: string): LinkTarget | null {
  let u: URL;
  try {
    u = new URL(link);
  } catch {
    return null;
  }
  if (u.protocol !== "ps4upload:") return null;
  // ps4upload://games/x parses with host "games" in some engines and as a path in others.
  const parts = [u.host, ...u.pathname.split("/")].filter((p) => p !== "");
  if (parts.length === 0 || parts.length > 2 || !parts.every((p) => PART.test(p))) return null;
  const screen = parts[0].toLowerCase();
  // A friend's Play Room invite (the guest page's "Open in the PS4Upload app"): Join with it.
  if (screen === "join" && parts.length === 1) {
    const invite = joinLinkFromAppLink(`ps4upload://join${u.search}`);
    return invite ? { route: `/play?mode=friend&join=${encodeURIComponent(invite)}`, packages: [] } : null;
  }
  // A phone controller's link (the /pad page's "Open in the app"): this device as the controller.
  if (screen === "pad" && parts.length === 1) {
    const pad = parsePadLink(new URLSearchParams(u.search).get("link") ?? "");
    return pad ? { route: padRoute(pad), packages: [] } : null;
  }
  // An invite to a PS4 (another device's Connection › Invite a device): Connection, the Add card
  // filled in with it.
  if (screen === "console" && parts.length === 1) {
    return parseInvite(link) ? { route: `/connection?invite=${encodeURIComponent(link.trim())}`, packages: [] } : null;
  }
  // A friend's Share link (the website's share page): the Share screen, the link filled in.
  if (screen === "receive" && parts.length === 1) {
    const shared = new URLSearchParams(u.search).get("link")?.trim() ?? "";
    return isShareLink(shared) ? { route: `/share?receive=${encodeURIComponent(shared)}`, packages: [] } : null;
  }
  if (!SCREENS.has(screen)) return null;
  const params = new URLSearchParams(u.search);
  if (screen === "install" || screen === "send") {
    const url = params.get("url")?.trim() ?? "";
    return { route: "/send", packages: url && isPackageLink(url) ? [url] : [] };
  }
  if (screen === "play") {
    // What a page may not do by itself: start a game (and the stream with it), or make this device
    // a controller (PadRemote asks first).
    params.delete("launch");
    if (parts.length > 1) params.set("ask", "1");
  }
  const query = params.toString();
  return { route: `/${[screen, ...parts.slice(1)].join("/")}${query ? `?${query}` : ""}`, packages: [] };
}

/** The in-app screen for a controller link: /play/pad, through this app's engine relay. */
export function padRoute(pad: PadLink): string {
  const q = new URLSearchParams({
    url: `ws://${pad.authority}${pad.prefix ?? ""}/api/pad/ws`,
    name: pad.host,
    t: pad.key,
  });
  if (pad.watch) q.set("w", "1");
  return `/play/pad?${q}`;
}
