/**
 * Folder sizes (engine folder_sizes.rs) and the PS4's hardware details (`/api/ps4/hw/info`).
 * A folder's size is known once it was measured (Files' Measure sizes, or a "What takes space?"
 * walk), and kept with when it was measured. Not tried on a PS4 yet.
 */
import { request, type RequestOptions } from "./engine";

const q = encodeURIComponent;

export interface FolderSize {
  bytes: number;
  files: number;
  measuredAtMs: number;
  source: "measured" | "space";
  partial: boolean;
}

export interface FolderSizeQueue {
  rev: number;
  running: { addr: string; path: string } | null;
  queued: { addr: string; path: string }[];
  lastError: string | null;
  /** Known sizes are measured again in the background (Settings › Files & saves). */
  keepFresh: boolean;
}

export interface FolderSizes {
  dir: string;
  self: FolderSize | null;
  children: Record<string, FolderSize>;
  queue: FolderSizeQueue;
}

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}
const n = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : 0);

function size(v: unknown): FolderSize | null {
  const o = obj(v);
  if (typeof o.bytes !== "number") return null;
  return {
    bytes: n(o.bytes),
    files: n(o.files),
    measuredAtMs: n(o.measured_at_ms),
    source: o.source === "space" ? "space" : "measured",
    partial: o.partial === true,
  };
}

function place(v: unknown): { addr: string; path: string } | null {
  const o = obj(v);
  return typeof o.addr === "string" && typeof o.path === "string" ? { addr: o.addr, path: o.path } : null;
}

export function parseQueue(v: unknown): FolderSizeQueue {
  const o = obj(v);
  return {
    rev: n(o.rev),
    running: place(o.running),
    queued: (Array.isArray(o.queued) ? o.queued : []).map(place).filter((p): p is { addr: string; path: string } => !!p),
    lastError: typeof o.last_error === "string" ? o.last_error : null,
    keepFresh: o.keep_fresh === true,
  };
}

export function parseFolderSizes(v: unknown): FolderSizes {
  const o = obj(v);
  const children: Record<string, FolderSize> = {};
  for (const [k, c] of Object.entries(obj(o.children))) {
    const s = size(c);
    if (s) children[k] = s;
  }
  return { dir: typeof o.dir === "string" ? o.dir : "/", self: size(o.self), children, queue: parseQueue(o.queue) };
}

export async function getFolderSizes(addr: string, dir: string, opts?: RequestOptions): Promise<FolderSizes> {
  return parseFolderSizes(await request(`/api/ps4/folder-sizes?addr=${q(addr)}&dir=${q(dir)}`, opts));
}

/** Measure every folder directly in `dir` (or the folders in `paths`). */
export async function measureFolderSizes(
  addr: string,
  what: { dir: string } | { paths: string[] },
  opts?: RequestOptions,
): Promise<FolderSizeQueue> {
  return parseQueue(await request("/api/ps4/folder-sizes/measure", { method: "POST", json: { addr, ...what }, ...opts }));
}

export async function cancelFolderSizes(addr: string, opts?: RequestOptions): Promise<FolderSizeQueue> {
  return parseQueue(await request("/api/ps4/folder-sizes/cancel", { method: "POST", json: { addr }, ...opts }));
}

/** Whether this PS4 has folders being measured or waiting. */
export async function getFolderSizeQueue(opts?: RequestOptions): Promise<FolderSizeQueue> {
  return parseQueue(await request("/api/ps4/folder-sizes/queue", opts));
}

/** "Keep folder sizes fresh": the sizes Files knows are measured again, at most once a day, only
 *  in folders opened there and only while no upload runs on that PS4. */
export async function setKeepFoldersFresh(on: boolean, opts?: RequestOptions): Promise<FolderSizeQueue> {
  return parseQueue(await request("/api/ps4/folder-sizes/settings", { method: "POST", json: { keep_fresh: on }, ...opts }));
}

export function measuringFor(queue: FolderSizeQueue, addr: string): boolean {
  return queue.running?.addr === addr || queue.queued.some((p) => p.addr === addr);
}

export interface HwInfo {
  model: string | null;
  cpus: number | null;
  memory: number | null;
  /** The system software as 0xMMmm0000. */
  sdkVersion: number | null;
  uptimeS: number | null;
  /** The load over 1, 5 and 15 minutes; null from a helper that does not say. */
  load: number[] | null;
}

const numOrNull = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : null);

export function parseHwInfo(v: unknown): HwInfo {
  const o = obj(v);
  return {
    model: typeof o.model === "string" && o.model.trim() ? o.model.trim() : null,
    cpus: numOrNull(o.cpus),
    memory: numOrNull(o.memory),
    sdkVersion: numOrNull(o.sdk_version),
    uptimeS: numOrNull(o.uptime_s),
    load: Array.isArray(o.load) && o.load.length === 3 && o.load.every((n) => numOrNull(n) !== null) ? (o.load as number[]) : null,
  };
}

export async function getHwInfo(addr: string, opts?: RequestOptions): Promise<HwInfo> {
  return parseHwInfo(await request(`/api/ps4/hw/info?addr=${q(addr)}`, opts));
}

/** 0x09000000 → "9.00"; 0x07550000 → "7.55". */
export function systemSoftware(v: number | null): string | null {
  if (v === null || v <= 0) return null;
  const hex = (v >>> 16).toString(16).padStart(4, "0");
  const major = parseInt(hex.slice(0, 2), 10);
  const minor = hex.slice(2, 4);
  return Number.isFinite(major) && /^\d\d$/.test(minor) ? `${major}.${minor}` : null;
}
