/**
 * Payload playlists: named lists of payloads sent to a PS4 in order, each with a wait after it
 * (Payloads › Send payload). The pure part; state/payloadPlaylists.ts keeps and runs them.
 */

import { validLoaderPort } from "./payloads";

export interface PlaylistStep {
  /** A .elf or .bin on the computer the engine runs on. */
  path: string;
  /** How long to wait after it was sent. */
  sleepMs: number;
  /** The loader's port, when it is not the one saved for the PS4. */
  port?: number;
}

export interface Playlist {
  id: string;
  name: string;
  steps: PlaylistStep[];
  /** Go on with the next step when one cannot be sent. */
  continueOnFailure: boolean;
  /** When it was last started (ms since the epoch). */
  lastRunAt?: number;
}

/** "Playlist on connect": one playlist that runs when a PS4's helper starts to answer. */
export interface AutoLoader {
  enabled: boolean;
  playlistId: string | null;
}

export interface PlaylistDoc {
  playlists: Playlist[];
  autoLoader: AutoLoader;
}

export const EMPTY_DOC: PlaylistDoc = { playlists: [], autoLoader: { enabled: false, playlistId: null } };

/** The longest wait after a step. */
export const MAX_SLEEP_S = 600;

/** Seconds as typed, as milliseconds: whole, never negative, at most MAX_SLEEP_S. */
export function sleepMsFrom(seconds: string | number): number {
  const n = Number(seconds);
  return Number.isFinite(n) ? Math.round(Math.min(MAX_SLEEP_S, Math.max(0, n)) * 1000) : 0;
}

/** Where a step goes: its own port, when it has one a payload may go to, else the PS4's. */
export function stepPort(step: PlaylistStep, saved: number): number {
  return validLoaderPort(step.port) ? step.port : saved;
}

export function isPayloadPath(path: string): boolean {
  return /\.(elf|bin)$/i.test(path);
}


function step(v: unknown): PlaylistStep | null {
  const o = (v ?? {}) as Record<string, unknown>;
  if (typeof o.path !== "string" || !o.path) return null;
  const ms = typeof o.sleepMs === "number" ? o.sleepMs : 0;
  return { path: o.path, sleepMs: sleepMsFrom(ms / 1000), ...(validLoaderPort(o.port) ? { port: o.port } : {}) };
}

function playlist(v: unknown): Playlist | null {
  const o = (v ?? {}) as Record<string, unknown>;
  if (typeof o.id !== "string" || !o.id || typeof o.name !== "string") return null;
  return {
    id: o.id,
    name: o.name,
    steps: (Array.isArray(o.steps) ? o.steps : []).map(step).filter((s): s is PlaylistStep => s !== null),
    continueOnFailure: o.continueOnFailure === true,
    ...(typeof o.lastRunAt === "number" ? { lastRunAt: o.lastRunAt } : {}),
  };
}

/** A stored document, with anything unreadable left out; null when there is none. */
export function parseDoc(raw: string | null): PlaylistDoc | null {
  let v: Record<string, unknown>;
  try {
    v = JSON.parse(raw ?? "null") as Record<string, unknown>;
  } catch {
    return null;
  }
  if (!v || typeof v !== "object" || !Array.isArray(v.playlists)) return null;
  const a = (v.autoLoader ?? {}) as Record<string, unknown>;
  const playlists = v.playlists.map(playlist).filter((p): p is Playlist => p !== null);
  const id = typeof a.playlistId === "string" && playlists.some((p) => p.id === a.playlistId) ? a.playlistId : null;
  return { playlists, autoLoader: { enabled: a.enabled === true, playlistId: id } };
}

/** The one playlist of 0.0.15 and before (`{paths, gap}`), as a list of playlists. */
export function docFromOld(raw: string | null, name: string, id: string): PlaylistDoc | null {
  try {
    const o = JSON.parse(raw ?? "null") as { paths?: unknown; gap?: unknown } | null;
    const paths = Array.isArray(o?.paths) ? o.paths.filter((p): p is string => typeof p === "string" && !!p) : [];
    if (!paths.length) return null;
    const sleepMs = typeof o?.gap === "number" ? sleepMsFrom(o.gap) : 5000;
    return { ...EMPTY_DOC, playlists: [{ id, name, steps: paths.map((path) => ({ path, sleepMs })), continueOnFailure: false }] };
  } catch {
    return null;
  }
}

/** `list` with the item at `index` one place up (-1) or down (1). */
export function moved<T>(list: readonly T[], index: number, by: -1 | 1): T[] {
  const out = [...list];
  const to = index + by;
  if (index < 0 || index >= out.length || to < 0 || to >= out.length) return out;
  [out[index], out[to]] = [out[to], out[index]];
  return out;
}

/** `name`, or "name 2", "name 3"... when it is taken. */
export function freeName(name: string, taken: readonly string[]): string {
  let out = name;
  for (let n = 2; taken.includes(out); n++) out = `${name} ${n}`;
  return out;
}

const EXPORT_KIND = "ps4upload-playlists";

/** The file Export saves. */
export function exportText(doc: PlaylistDoc): string {
  return JSON.stringify({ kind: EXPORT_KIND, version: 1, playlists: doc.playlists, autoLoader: doc.autoLoader }, null, 2);
}

/** The playlists of an exported file, with new ids and names that are free here. A file never
 *  turns the playlist on connect on. Throws when it is not one of ours. */
export function importText(text: string, here: readonly Playlist[], newId: () => string): Playlist[] {
  const v = JSON.parse(text) as { kind?: unknown };
  const doc = v?.kind === EXPORT_KIND ? parseDoc(text) : null;
  if (!doc) throw new Error("not a playlists file");
  const taken = here.map((p) => p.name);
  return doc.playlists.map(({ lastRunAt: _gone, ...p }) => {
    const name = freeName(p.name, taken);
    taken.push(name);
    return { ...p, id: newId(), name };
  });
}

const base = (path: string) => (path.split(/[\\/]/).pop() ?? path).toLowerCase();

/**
 * Whether a run nobody asked for may send this step. Not what already runs there (its file's name
 * is in the process list), and never a homebrew enabler: one sent to a PS4 that has it already
 * can take the PS4 down. A person's Run sends every step.
 */
export function mayAutoSend(path: string, running: readonly string[]): boolean {
  const name = base(path);
  if (/goldhen|nexhen|(^|[^a-z])hen([^a-z]|$)|mira|jailbreak|kstuff|exploit/.test(name)) return false;
  return !running.some((p) => p.toLowerCase() === name);
}
