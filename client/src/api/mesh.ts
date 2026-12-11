/**
 * The devices that use a PS4, as its helper lists them (the engine's /api/mesh/*, PS5Upload's
 * routes and JSON). An older helper answers `{"supported": false}` and an older engine 404: both
 * read as "not supported", and the app then shows nothing about devices.
 */
import { EngineError, request, type RequestOptions } from "./engine";

export interface MeshActivityItem {
  kind: string;
  title?: string;
  pct?: number | null;
  stage?: string;
  count?: number;
  /** Remote Play: where a phone joins this device's session as a controller (pad_link.rs). */
  pad?: string;
  /** Remote Play with a Play Room open: people nearby may join (they are asked). */
  join?: MeshJoin;
}

/** A Play Room's host as the other apps on the network see it. */
export interface MeshJoin {
  code: string;
  players: number;
  max: number;
  host_name: string;
  console_name: string;
  game_title?: string | null;
  /** The guest socket: ws://<host computer>:<port>/api/join/ws */
  ws: string;
}

export interface MeshDevice {
  id: string;
  name: string;
  /** The name someone gave it; "" when none. */
  nick: string;
  /** "desktop" | "android" | "ios" | "docker"; "" for an app that did not say. */
  kind: string;
  os: string;
  /** Its app's version; "" when it did not say. */
  app: string;
  /** On the PS4's clock, ms. */
  first: number;
  last: number;
  ip: string;
  online: boolean;
  blocked: boolean;
  activity: MeshActivityItem[];
}

/** A device waiting to be let in, while the PS4 asks before new devices connect. */
export interface MeshAsk {
  id: string;
  name: string;
  ip: string;
  at: number;
}

export interface MeshEvent {
  seq: number;
  at: number;
  kind: string;
  by: string;
  text: string;
}

export interface MeshState {
  rev: number;
  /** The PS4's clock, ms. */
  now: number;
  /** This device's id. */
  you: string;
  requireApproval: boolean;
  asks: MeshAsk[];
  devices: MeshDevice[];
  events: MeshEvent[];
  ev: number;
}

export type MeshStateAnswer =
  | { supported: false }
  | { supported: true; same: true }
  | ({ supported: true; same?: false } & MeshState);

const str = (v: unknown) => (typeof v === "string" ? v : "");
const num = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : 0);
const list = (v: unknown): Record<string, unknown>[] =>
  Array.isArray(v) ? v.filter((x): x is Record<string, unknown> => !!x && typeof x === "object") : [];

/** A friend's Play Room, kept only when it can be joined (a socket and a code). */
function toJoin(v: unknown): MeshJoin | undefined {
  if (!v || typeof v !== "object") return undefined;
  const j = v as Record<string, unknown>;
  if (typeof j.ws !== "string" || !j.ws || typeof j.code !== "string" || !j.code) return undefined;
  return {
    code: j.code,
    players: num(j.players),
    max: num(j.max),
    host_name: str(j.host_name),
    console_name: str(j.console_name),
    game_title: typeof j.game_title === "string" ? j.game_title : null,
    ws: j.ws,
  };
}

function toItems(v: unknown): MeshActivityItem[] {
  return list(v)
    .map((x) => ({
      kind: str(x.kind),
      title: typeof x.title === "string" ? x.title : undefined,
      pct: typeof x.pct === "number" ? x.pct : null,
      stage: typeof x.stage === "string" ? x.stage : undefined,
      count: typeof x.count === "number" ? x.count : undefined,
      pad: typeof x.pad === "string" ? x.pad : undefined,
      join: toJoin(x.join),
    }))
    .filter((x) => x.kind);
}

/** The engine's answer, checked field by field. */
export function toMeshState(b: Record<string, unknown>): MeshStateAnswer {
  if (b.supported !== true) return { supported: false };
  if (b.same === true) return { supported: true, same: true };
  const settings = (b.settings ?? {}) as Record<string, unknown>;
  return {
    supported: true,
    rev: num(b.rev),
    now: num(b.now),
    you: str(b.you),
    requireApproval: settings.require_approval === true,
    asks: list(b.asks)
      .map((a) => ({ id: str(a.id), name: str(a.name), ip: str(a.ip), at: num(a.at) }))
      .filter((a) => a.id),
    devices: list(b.devices)
      .map((d) => ({
        id: str(d.id),
        name: str(d.name),
        nick: str(d.nick),
        kind: str(d.kind),
        os: str(d.os),
        app: str(d.app),
        first: num(d.first),
        last: num(d.last),
        ip: str(d.ip),
        online: d.online === true,
        blocked: d.blocked === true,
        activity: toItems(d.activity),
      }))
      .filter((d) => d.id),
    events: list(b.events).map((e) => ({ seq: num(e.seq), at: num(e.at), kind: str(e.kind), by: str(e.by), text: str(e.text) })),
    ev: num(b.ev),
  };
}

async function call(path: string, opts: RequestOptions = {}): Promise<Record<string, unknown>> {
  try {
    const v = await request(path, { quiet: true, timeoutMs: 15000, ...opts });
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
  } catch (e) {
    if (e instanceof EngineError && e.status === 404) return { supported: false };
    throw e;
  }
}

const post = (path: string, json: object, opts?: RequestOptions) => call(path, { method: "POST", json, ...opts });

export async function fetchMeshState(
  addr: string,
  since: number,
  ev: number,
  client: string,
  opts?: RequestOptions,
): Promise<MeshStateAnswer> {
  const q = new URLSearchParams({ addr, since: String(since), ev: String(ev), client });
  return toMeshState(await call(`/api/mesh/state?${q}`, opts));
}

/** What this window is doing on the PS4, for its other devices to see. */
export async function postMeshActivity(addr: string, client: string, items: MeshActivityItem[], opts?: RequestOptions): Promise<void> {
  await post("/api/mesh/activity", { addr, client, items }, opts);
}

export type MeshDeviceOp = "rename" | "remove" | "block" | "unblock" | "allow" | "decline";

export async function meshDevice(addr: string, op: MeshDeviceOp, id: string, name?: string, opts?: RequestOptions): Promise<void> {
  await post("/api/mesh/device", { addr, op, id, ...(name === undefined ? {} : { name }) }, opts);
}

export async function meshRequireApproval(addr: string, on: boolean, opts?: RequestOptions): Promise<void> {
  await post("/api/mesh/settings", { addr, require_approval: on }, opts);
}

export async function meshAnnounce(addr: string, kind: string, text: string, opts?: RequestOptions): Promise<void> {
  await post("/api/mesh/announce", { addr, kind, text }, opts);
}

/** Renames this device everywhere (its name on every PS4). */
export async function setMeshName(name: string, opts?: RequestOptions): Promise<void> {
  await post("/api/mesh/me", { name }, opts);
}

// ---- the documents a PS4 keeps for its devices ----

export type DocAnswer = { supported: false } | { supported: true; rev: number; doc: Record<string, unknown> | null };

const asObject = (v: unknown) => (v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null);

/** A document; `rev` 0 and `doc` null when never written. Not supported: an older helper. */
export async function meshDocGet(addr: string, name: string, opts?: RequestOptions): Promise<DocAnswer> {
  const b = await call(`/api/mesh/doc?${new URLSearchParams({ addr, name })}`, opts);
  return b.supported === true ? { supported: true, rev: num(b.rev), doc: asObject(b.doc) } : { supported: false };
}

export type DocPutAnswer =
  | { supported: false }
  | { supported: true; saved: true; rev: number }
  /** Another device wrote since `base`: what is there now. */
  | { supported: true; saved: false; rev: number; doc: Record<string, unknown> | null };

export async function meshDocPut(
  addr: string,
  name: string,
  base: number,
  doc: Record<string, unknown>,
  opts?: RequestOptions,
): Promise<DocPutAnswer> {
  const b = await post("/api/mesh/doc", { addr, name, base, doc }, opts);
  if (b.supported !== true) return { supported: false };
  if (b.saved === true) return { supported: true, saved: true, rev: num(b.rev) };
  return { supported: true, saved: false, rev: num(b.rev), doc: asObject(b.doc) };
}

/** This device's name, as every PS4 lists it. */
export async function meshMyName(opts?: RequestOptions): Promise<string> {
  return str((await call("/api/mesh/me", opts)).name);
}
