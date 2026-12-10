// A phone as a controller for the PS4's Remote Play, or a device that watches it: the engine's
// link (pad_link.rs, `/api/ps4/rp/pad-link`), the phones on it and the ones asking.
import { useEffect, useState } from "react";
import { getEngineUrl } from "../../state/engine";
import { useTr } from "../../state/lang";
import { readNetInvite, readPeers, type NetInvite, type NetPeer } from "./playTogetherState";

/** The phones link of this engine's Remote Play session (pad_link.rs). */
export interface PadLinkState {
  open: boolean;
  /** The QR code's address, while the link is open. */
  url: string | null;
  /** Every address of this computer a phone may reach, best first (`url` is the first). */
  urls: string[];
  /** What the phone app connects to (it asks; this computer allows). */
  pad_ws: string | null;
  /** Internet links may be made (Settings › Play Room); null: an engine from before them. */
  internetInvites: boolean | null;
  /** The internet link, once made (POST /api/ps4/rp/pad-link/internet). */
  internet: NetInvite | null;
  pads: Array<{ id: number; name: string; watch?: boolean; control?: boolean; via?: "internet" }>;
  /** Phones waiting for this computer's answer (an internet phone always asks first). */
  pending: Array<{ id: number; name: string; watch?: boolean; via?: "internet" }>;
  /** Internet phones' connections the engine knows of: those still connecting, or that failed. */
  netPeers: NetPeer[];
}

/** A phone's name on this computer's list: what it calls itself, in this app's language when it
 *  is one of the /pad page's device words (or gave none). */
export function phoneName(tr: ReturnType<typeof useTr>, name: string): string {
  switch (name) {
    case "iphone":
      return "iPhone";
    case "ipad":
      return "iPad";
    case "android":
      return tr("rp_phone_name_android");
    case "":
    case "phone":
      return tr("rp_phone_name_phone");
    default:
      return name;
  }
}

const EMPTY: PadLinkState = {
  open: false,
  url: null,
  urls: [],
  pad_ws: null,
  internetInvites: null,
  internet: null,
  pads: [],
  pending: [],
  netPeers: [],
};

/** The engine's answer, checked field by field (an older or odd one never breaks the page). */
export function readPadLink(v: unknown): PadLinkState {
  const o = (v ?? {}) as Record<string, unknown>;
  const list = (x: unknown) =>
    (Array.isArray(x) ? x : [])
      .filter(
        (p): p is { id: number; name: string } =>
          !!p && typeof p.id === "number" && typeof p.name === "string",
      )
      .map((p) => {
        const o = p as {
          id: number;
          name: string;
          watch?: unknown;
          control?: unknown;
          via?: unknown;
        };
        return {
          id: o.id,
          name: o.name,
          ...(o.watch === true ? { watch: true } : {}),
          ...(o.control === true ? { control: true } : {}),
          ...(o.via === "internet" ? { via: "internet" as const } : {}),
        };
      });
  return {
    open: o.open === true,
    internetInvites: typeof o.internet_invites === "boolean" ? o.internet_invites : null,
    internet: readNetInvite(o.internet),
    url: typeof o.url === "string" ? o.url : null,
    urls: Array.isArray(o.urls)
      ? o.urls.filter((u): u is string => typeof u === "string")
      : [],
    pad_ws: typeof o.pad_ws === "string" ? o.pad_ws : null,
    pads: list(o.pads),
    pending: list(o.pending).map(({ id, name, watch, via }) => ({ id, name, ...(watch ? { watch } : {}), ...(via ? { via } : {}) })),
    netPeers: readPeers((o.internet as { peers?: unknown } | null | undefined)?.peers),
  };
}

async function call(path: string, body?: object): Promise<PadLinkState | null> {
  try {
    const r = await fetch(`${getEngineUrl()}${path}`, {
      method: body ? "POST" : "GET",
      headers: body ? { "Content-Type": "application/json" } : undefined,
      body: body ? JSON.stringify(body) : undefined,
    });
    if (!r.ok) return null;
    return readPadLink(await r.json());
  } catch {
    return null;
  }
}

/** The link now; null when the engine doesn't say. */
export const padStatus = (addr: string) => call(`/api/ps4/rp/pad-link?addr=${encodeURIComponent(addr)}`);

/** The link as the engine has it, read every second and a half while `on`. */
export function usePadLink(
  on: boolean,
  consoleHost: string | null,
): [PadLinkState, (s: PadLinkState) => void] {
  const [state, setState] = useState<PadLinkState>(EMPTY);
  useEffect(() => {
    if (!on) return;
    let alive = true;
    const q = consoleHost ? `?addr=${encodeURIComponent(consoleHost)}` : "";
    const read = async () => {
      const s = await call(`/api/ps4/rp/pad-link${q}`);
      if (alive && s) setState(s);
    };
    void read();
    const t = window.setInterval(() => void read(), 1500);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, [on, consoleHost]);
  return [state, setState];
}

export const openPadLink = (open: boolean, consoleHost: string | null) =>
  call("/api/ps4/rp/pad-link", { open, addr: consoleHost });
export const decidePad = (id: number, allow: boolean) =>
  call("/api/ps4/rp/pad-link/decide", { id, allow });
export const kickPad = (id: number) =>
  call("/api/ps4/rp/pad-link/kick", { id });
/** Hand a watcher the controller, or take it back (watch party). */
export const padControl = (id: number, on: boolean) =>
  call("/api/ps4/rp/pad-link/control", { id, on });

/** The internet link (made with the link, the same one again unless `renew`: a new room and key,
 *  the old link stops working). A refusal says why (`internet_off`, `hub_url`…). */
export async function padInternet(
  consoleHost: string | null,
  renew = false,
): Promise<{ state: PadLinkState | null; error: string | null }> {
  try {
    const r = await fetch(`${getEngineUrl()}/api/ps4/rp/pad-link/internet`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ addr: consoleHost, new: renew }),
    });
    const v: unknown = await r.json().catch(() => null);
    if (r.ok) return { state: readPadLink(v), error: null };
    const e = (v as { error?: unknown } | null)?.error;
    return { state: null, error: typeof e === "string" ? e : `http_${r.status}` };
  } catch {
    return { state: null, error: "engine" };
  }
}

/** The link that only watches (pad page, `w=1`). */
export const watchUrl = (padUrl: string) => `${padUrl}&w=1`;

/** A phone asking to be a controller over the internet. Every phone plays on the stream's own
 *  controller (Player 1), signed in as this console's own profile: one Allow hands someone the host's
 *  profile, saves and trophies. A LAN QR phone is the host's own and asks nothing of the kind. */
export function playsAsHost(p: PadLinkState["pending"][number]): boolean {
  return p.via === "internet" && !p.watch;
}

/** What a tap on Allow does: arm it first for a phone that would play as the host, else allow. */
export function allowTap(p: PadLinkState["pending"][number], armed: boolean): "arm" | "allow" {
  return playsAsHost(p) && !armed ? "arm" : "allow";
}

/** What a phone asking wants, in words: to play or to watch, and "· Internet" from afar. A phone
 *  over the internet that would play is told as what it is: control of the PS4 as the host. */
export function askText(tr: ReturnType<typeof useTr>, p: PadLinkState["pending"][number]): string {
  const name = phoneName(tr, p.name);
  if (playsAsHost(p)) {
    return tr(
      "rp_phone_ask_net_owner", { name });
  }
  const what = p.watch
    ? tr("rp_watch_ask", { name })
    : tr("rp_phone_ask", { name });
  return p.via === "internet" ? `${what} · ${tr("net_internet")}` : what;
}
