// Share (engine share/mod.rs): saves, captures and cheats sent to a friend. The sender makes a
// share and gets a link; the friend's engine opens it, accepts some of what is offered; the
// sender allows or declines; the files then go straight from one computer to the other. The
// engine checks everything again, on both sides.

import { request } from "./engine";

export type ShareKind = "save" | "media" | "cheats" | "controls" | "note";

/** One thing to share, as POST /api/share takes it. */
export interface ShareItemSpec {
  kind: ShareKind;
  /** The PS4 it is on. */
  console?: string;
  /** Captures (full paths on the PS4) or cheat files (their names). */
  paths?: string[];
  /** A save's user on that PS4 (8 hex digits). */
  user?: string;
  name?: string;
  text?: string;
  /** A game's controls. */
  data?: unknown;
}

export interface ShareCreate {
  from?: string;
  title?: string;
  title_id?: string;
  expires_in_s?: number;
  one_use?: boolean;
  items: ShareItemSpec[];
}

export type ShareRequestState = "asking" | "allowed" | "sending" | "done" | "declined" | "cancelled" | "left";

export interface ShareRequest {
  request: number;
  name: string;
  wants: string[];
  wants_names: string[];
  state: ShareRequestState;
  bytes_done: number;
  bytes_total: number;
}

export interface ShareView {
  id: string;
  /** open | used | expired | cancelled */
  state: string;
  title: string;
  expires_in_s: number;
  /** null while the hub can't be reached (and nothing else leads here). */
  url: string | null;
  /** "anywhere": the internet link (works on the Wi-Fi too); "wifi": the home network's only. */
  works: "anywhere" | "wifi";
  requests: ShareRequest[];
}

export type ReceiveState =
  | "connecting"
  | "offered"
  | "asking"
  | "receiving"
  | "reconnecting"
  | "done"
  | "declined"
  | "cancelled"
  | "failed"
  | "refused";

export interface OfferedItem {
  id: string;
  kind: ShareKind;
  name: string;
  title_id: string | null;
  size: number;
  files: number;
}

export interface ReceiveView {
  id: string;
  state: ReceiveState;
  from: string;
  title: string;
  title_id: string | null;
  items: OfferedItem[];
  accepted: string[];
  bytes_done: number;
  bytes_total: number;
  error: string | null;
  /** Why it failed, where the engine has a word for it (`unverified_sender`). */
  reason?: string | null;
  /** lan | tailscale | internet */
  path: string | null;
  dest: string | null;
  /** Where each item now is. */
  received: { item: string; path: string }[];
}

export interface ShareHistoryEntry {
  at_ms: number;
  dir: "sent" | "received";
  name: string;
  items: string[];
  state: string;
}

export interface ShareList {
  shares: ShareView[];
  receives: ReceiveView[];
  history: ShareHistoryEntry[];
}

/** A save is copied from the PS4 before its link is made: slow. */
const LONG_MS = 10 * 60 * 1000;

const enc = encodeURIComponent;

const list = <T>(v: T[] | null | undefined): T[] => (Array.isArray(v) ? v : []);

// The screens go through these lists as they come: one an answer lacks (an older engine, a proxy's
// page) took the whole window down.
const wholeShare = (v: ShareView | null): ShareView =>
  ({ ...v, requests: list(v?.requests).map((r) => ({ ...r, wants: list(r.wants), wants_names: list(r.wants_names) })) }) as ShareView;
const wholeReceive = (v: ReceiveView | null): ReceiveView =>
  ({ ...v, items: list(v?.items), accepted: list(v?.accepted), received: list(v?.received) }) as ReceiveView;

export async function shareCreate(body: ShareCreate): Promise<ShareView> {
  return wholeShare(await request<ShareView>("/api/share", { method: "POST", json: body, timeoutMs: LONG_MS }));
}

export async function shareList(): Promise<ShareList> {
  const r = await request<Partial<ShareList> | null>("/api/share", { quiet: true });
  return {
    shares: list(r?.shares).map(wholeShare),
    receives: list(r?.receives).map(wholeReceive),
    history: list(r?.history).map((h) => ({ ...h, items: list(h.items) })),
  };
}

export async function shareGet(id: string): Promise<ShareView> {
  return wholeShare(await request<ShareView>(`/api/share/${enc(id)}`, { quiet: true }));
}

export async function shareDecide(id: string, ask: number, allow: boolean): Promise<ShareView> {
  return wholeShare(await request<ShareView>(`/api/share/${enc(id)}/decide`, { method: "POST", json: { request: ask, allow } }));
}

export async function shareCancel(id: string): Promise<ShareView> {
  return wholeShare(await request<ShareView>(`/api/share/${enc(id)}`, { method: "DELETE" }));
}

/** Opens a Share link on this engine; nothing is received until `receiveAccept`. */
export async function receiveOpen(link: string, name: string): Promise<string> {
  const r = await request<{ id: string }>("/api/share/receive", { method: "POST", json: { link, name } });
  return r.id;
}

export async function receiveGet(id: string): Promise<ReceiveView> {
  return wholeReceive(await request<ReceiveView>(`/api/share/receive/${enc(id)}`, { quiet: true }));
}

export async function receiveAccept(id: string, items: string[]): Promise<void> {
  await request(`/api/share/receive/${enc(id)}/accept`, { method: "POST", json: { items } });
}

export async function receiveCancel(id: string): Promise<void> {
  await request(`/api/share/receive/${enc(id)}`, { method: "DELETE" });
}

/** A received save over a user's own save of that game (the PS4's saves are backed up first).
 *  The uploads that put it there. */
export async function receiveUseSave(id: string, item: string, addr: string, user: string): Promise<string[]> {
  const r = await request<{ transfers?: string[] } | null>(`/api/share/receive/${enc(id)}/use-save`, {
    method: "POST",
    json: { addr, user, item },
    timeoutMs: LONG_MS,
  });
  return list(r?.transfers);
}

/** Received cheat files to where the PS4 reads them. The uploads that put them there. */
export async function receiveUseCheats(id: string, item: string, addr: string): Promise<string[]> {
  const r = await request<{ transfers?: string[] } | null>(`/api/share/receive/${enc(id)}/use-cheats`, {
    method: "POST",
    json: { addr, item },
    timeoutMs: 60_000,
  });
  return list(r?.transfers);
}

/** A received note's words ("" when there are none). */
export async function receiveNote(id: string, item: string): Promise<string> {
  const r = await request<{ files?: Record<string, unknown> }>(`/api/share/receive/${enc(id)}/data/${enc(item)}`);
  const note = r.files?.["note.txt"];
  return typeof note === "string" ? note : "";
}

/** A received game's controls as they came (shareModel's readSharedControls checks them); null for
 *  none. */
export async function receiveControls(id: string, item: string): Promise<unknown> {
  const r = await request<{ files?: Record<string, unknown> }>(`/api/share/receive/${enc(id)}/data/${enc(item)}`);
  return r.files?.["controls.json"] ?? null;
}

/** Whether `text` looks like a Share link (the website's or a home network's). */
export function isShareLink(text: string): boolean {
  const t = text.trim();
  return /^https?:\/\/[^#\s]+\/share\/?#/.test(t) && /[#&]room=[A-Za-z0-9_-]{8,64}/.test(t);
}
