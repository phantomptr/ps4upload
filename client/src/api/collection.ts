/**
 * The Collection's routes of the engine (API.md, "Collection"): every PS4 game you have, from
 * the folders it watches on this computer and the PS4's games list, grouped by game; covers;
 * extra copies and removing them; the list as CSV or JSON.
 */
import { ENGINE_URL, EngineError, parsePackage, request, type LibraryPackage, type RequestOptions } from "./engine";

const q = encodeURIComponent;

/** Walking folders on a network share can take a while. */
const SCAN_TIMEOUT_MS = 180_000;

export type TitleState =
  | "up_to_date"
  | "update_available"
  | "not_installed"
  | "needs_game"
  | "on_ps4_only"
  | "unknown";

const STATES: readonly TitleState[] = [
  "up_to_date",
  "update_available",
  "not_installed",
  "needs_game",
  "on_ps4_only",
  "unknown",
];

export type ExtraReason = "same" | "older";

/** One copy of a package: a package as the library reads it, plus where it was found. */
export interface CollectionCopy extends LibraryPackage {
  /** Found in a folder on this computer, or on a saved network source (read-only). */
  origin: "folder" | "source";
  /** The watched folder it was found in. */
  place: string;
  /** The newest copy of its kind (of its add-on, for an add-on). */
  newest: boolean;
  /** Why it is extra, when it is. */
  extra?: ExtraReason;
  /** The copy kept in its place. */
  kept?: string;
  /** A game folder, not a package: the Workshop makes a package of it. */
  folder?: boolean;
  /** Shorter or longer than its header says (a copy that broke off, a missing part): it can't be installed. */
  incomplete?: boolean;
  /** When the file last changed (Unix seconds; 0 when not known). */
  modified?: number;
}

export interface CollectionAddOn {
  contentId: string;
  title: string;
  owned: boolean;
  /** On the PS4; undefined without a PS4. */
  installed?: boolean;
}

export interface CollectionTitle {
  titleId: string;
  name: string;
  /** "app" for an app installed on the PS4. */
  kind: "game" | "app";
  state: TitleState;
  installed?: {
    version: string;
    location: string;
    size: number;
    addOns: number;
    contentId?: string;
    /** "2026-01-15 08:12:34" as the PS4 keeps it. */
    installedAt?: string;
  };
  newestVersion: string;
  hasPackageIcon: boolean;
  copies: CollectionCopy[];
  addOns: CollectionAddOn[];
  missingAddOns: number;
  size: number;
  reclaimable: number;
  installNext: string[];
  installNextSize: number;
  merge?: { game: string; update: string; version: string };
}

export interface CollectionLibrary {
  folders: string[];
  titles: CollectionTitle[];
  unreadable: { path: string; why: string }[];
  truncated: string[];
  missingFolders: string[];
  /** Folders on network sources that could not be read now. */
  sourceErrors: { folder: string; why: string }[];
  /** The PS4's games were read. */
  ps4: boolean;
  /** Why they could not be, when a PS4 was named. */
  ps4Error: string | null;
  totals: {
    titles: number;
    packages: number;
    size: number;
    reclaimable: number;
    updateAvailable: number;
    notInstalled: number;
    onPs4Only: number;
  };
}

export interface CollectionSettings {
  folders: string[];
  onlineCovers: boolean;
  /** Removed copies can go to this computer's trash. */
  trash: boolean;
}

export interface ExtraSet {
  titleId: string;
  name: string;
  kind: string;
  reason: ExtraReason;
  keep: string;
  keepVersion: string;
  extra: { path: string; version: string; size: number }[];
  bytes: number;
}

export interface Extras {
  sets: ExtraSet[];
  sameBytes: number;
  olderBytes: number;
  trash: boolean;
}

export interface RemoveResult {
  mode: "trash" | "delete";
  removed: string[];
  /** `code` (a copy on a server, a game folder): `in_use`, `read_only`, `offline`, `gone`, `holds_others`, `other`; else "". */
  failed: { path: string; code: string; why: string }[];
  freed: number;
}

type Obj = Record<string, unknown>;

function obj(v: unknown): Obj {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Obj) : {};
}

function arr(v: unknown): unknown[] {
  return Array.isArray(v) ? v : [];
}

function s(v: unknown): string {
  return typeof v === "string" ? v : "";
}

function n(v: unknown): number {
  return typeof v === "number" && Number.isFinite(v) ? v : 0;
}

function strings(v: unknown): string[] {
  return arr(v).filter((x): x is string => typeof x === "string");
}

function parseCopy(v: unknown): CollectionCopy | null {
  const p = parsePackage(v);
  if (!p) return null;
  const o = obj(v);
  const extra = o.extra === "same" || o.extra === "older" ? o.extra : undefined;
  return {
    ...p,
    origin: o.origin === "source" ? "source" : "folder",
    place: s(o.place),
    newest: o.newest === true,
    modified: n(o.modified),
    ...(o.folder === true ? { folder: true } : {}),
    ...(o.incomplete === true ? { incomplete: true } : {}),
    ...(extra ? { extra } : {}),
    ...(typeof o.kept === "string" ? { kept: o.kept } : {}),
  };
}

export function parseTitle(v: unknown): CollectionTitle | null {
  const o = obj(v);
  const name = s(o.name);
  if (!name) return null;
  const state = STATES.find((x) => x === o.state) ?? "unknown";
  const inst = o.installed && typeof o.installed === "object" ? obj(o.installed) : null;
  const merge = o.merge && typeof o.merge === "object" ? obj(o.merge) : null;
  return {
    titleId: s(o.title_id),
    name,
    kind: o.kind === "app" ? "app" : "game",
    state,
    ...(inst
      ? {
          installed: {
            version: s(inst.version),
            location: s(inst.location),
            size: n(inst.size),
            addOns: n(inst.add_ons),
            contentId: s(inst.content_id),
            installedAt: s(inst.installed_at),
          },
        }
      : {}),
    newestVersion: s(o.newest_version),
    hasPackageIcon: o.has_package_icon === true,
    copies: arr(o.copies)
      .map(parseCopy)
      .filter((c): c is CollectionCopy => !!c),
    addOns: arr(o.add_ons).map((a) => {
      const x = obj(a);
      return {
        contentId: s(x.content_id),
        title: s(x.title),
        owned: x.owned === true,
        ...(typeof x.installed === "boolean" ? { installed: x.installed } : {}),
      };
    }),
    missingAddOns: n(o.missing_add_ons),
    size: n(o.size),
    reclaimable: n(o.reclaimable),
    installNext: strings(o.install_next),
    installNextSize: n(o.install_next_size),
    ...(merge && s(merge.game) && s(merge.update)
      ? { merge: { game: s(merge.game), update: s(merge.update), version: s(merge.version) } }
      : {}),
  };
}

export function parseLibrary(v: unknown): CollectionLibrary {
  const o = obj(v);
  const t = obj(o.totals);
  return {
    folders: strings(o.folders),
    titles: arr(o.titles)
      .map(parseTitle)
      .filter((x): x is CollectionTitle => !!x),
    unreadable: arr(o.unreadable).map((u) => ({ path: s(obj(u).path), why: s(obj(u).why) })),
    truncated: strings(o.truncated),
    missingFolders: strings(o.missing_folders),
    sourceErrors: arr(o.source_errors).map((e) => ({ folder: s(obj(e).folder), why: s(obj(e).why) })),
    ps4: o.ps4 === true,
    ps4Error: typeof o.ps4_error === "string" && o.ps4_error ? o.ps4_error : null,
    totals: {
      titles: n(t.titles),
      packages: n(t.packages),
      size: n(t.size),
      reclaimable: n(t.reclaimable),
      updateAvailable: n(t.update_available),
      notInstalled: n(t.not_installed),
      onPs4Only: n(t.on_ps4_only),
    },
  };
}

function parseSettings(v: unknown): CollectionSettings {
  const o = obj(v);
  return { folders: strings(o.folders), onlineCovers: o.online_covers !== false, trash: o.trash === true };
}

export function parseExtras(v: unknown): Extras {
  const o = obj(v);
  return {
    sets: arr(o.sets).map((x) => {
      const e = obj(x);
      return {
        titleId: s(e.title_id),
        name: s(e.name),
        kind: s(e.kind),
        reason: e.reason === "older" ? "older" : "same",
        keep: s(e.keep),
        keepVersion: s(e.keep_version),
        extra: arr(e.extra).map((c) => ({ path: s(obj(c).path), version: s(obj(c).version), size: n(obj(c).size) })),
        bytes: n(e.bytes),
      };
    }),
    sameBytes: n(o.same_bytes),
    olderBytes: n(o.older_bytes),
    trash: o.trash === true,
  };
}

const addrPart = (addr?: string, first = true) => (addr ? `${first ? "?" : "&"}addr=${q(addr)}` : "");

export async function getCollectionSettings(opts?: RequestOptions): Promise<CollectionSettings> {
  return parseSettings(await request("/api/collection/settings", opts));
}

/** A call the shared request helper does not make (a PUT, or an answer that is not JSON): the
 *  body as text, or the engine's error. */
async function raw(path: string, init: RequestInit = {}, baseUrl = ENGINE_URL): Promise<string> {
  let res: Response;
  try {
    res = await fetch(`${baseUrl}${path}`, init);
  } catch (e) {
    throw new EngineError("unreachable", e instanceof Error ? e.message : String(e));
  }
  const text = await res.text().catch(() => "");
  if (!res.ok) {
    let o: Obj = {};
    try {
      o = obj(JSON.parse(text));
    } catch {
      // Not JSON: the status says it.
    }
    throw new EngineError(
      "http",
      typeof o.error === "string" ? o.error : `HTTP ${res.status}`,
      res.status,
      typeof o.reason === "string" ? o.reason : undefined,
    );
  }
  return text;
}

export async function putCollectionSettings(
  next: { folders?: string[]; onlineCovers?: boolean },
  baseUrl = ENGINE_URL,
): Promise<CollectionSettings> {
  const body: Obj = {};
  if (next.folders) body.folders = next.folders;
  if (next.onlineCovers !== undefined) body.online_covers = next.onlineCovers;
  const text = await raw(
    "/api/collection/settings",
    { method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) },
    baseUrl,
  );
  return parseSettings(JSON.parse(text || "{}"));
}

export async function getCollection(addr?: string, opts?: RequestOptions): Promise<CollectionLibrary> {
  return parseLibrary(
    await request(`/api/collection/library${addrPart(addr)}`, { timeoutMs: SCAN_TIMEOUT_MS, ...opts }),
  );
}

export async function getCollectionTitle(
  titleId: string,
  addr?: string,
  opts?: RequestOptions,
): Promise<{ title: CollectionTitle; ps4: boolean; ps4Error: string | null }> {
  const v = await request(`/api/collection/games/${q(titleId)}${addrPart(addr)}`, {
    timeoutMs: SCAN_TIMEOUT_MS,
    ...opts,
  });
  const title = parseTitle(v);
  if (!title) throw new EngineError("bad_response", "the engine's answer had no game");
  const o = obj(v);
  return {
    title,
    ps4: o.ps4 === true,
    ps4Error: typeof o.ps4_error === "string" && o.ps4_error ? o.ps4_error : null,
  };
}

export function collectionCoverUrl(titleId: string, addr?: string, baseUrl = ENGINE_URL): string {
  return `${baseUrl}/api/collection/games/${q(titleId)}/cover${addrPart(addr)}`;
}

export async function getExtras(opts?: RequestOptions): Promise<Extras> {
  return parseExtras(await request("/api/collection/extras", { timeoutMs: SCAN_TIMEOUT_MS, ...opts }));
}

export function removeExtras(paths: string[], forGood: boolean, opts?: RequestOptions): Promise<RemoveResult> {
  return remove("/api/collection/extras/remove", paths, forGood, opts);
}

/** Removes any copies in the watched folders, the last one of a game too. */
export function removeCopies(paths: string[], forGood: boolean, opts?: RequestOptions): Promise<RemoveResult> {
  return remove("/api/collection/copies/remove", paths, forGood, opts);
}

async function remove(route: string, paths: string[], forGood: boolean, opts?: RequestOptions): Promise<RemoveResult> {
  const o = obj(
    await request(route, {
      method: "POST",
      json: { paths, for_good: forGood },
      timeoutMs: SCAN_TIMEOUT_MS,
      ...opts,
    }),
  );
  return {
    mode: o.mode === "delete" ? "delete" : "trash",
    removed: strings(o.removed),
    failed: arr(o.failed).map((f) => ({ path: s(obj(f).path), code: s(obj(f).code), why: s(obj(f).why) })),
    freed: n(o.freed),
  };
}

/** A copy's name now (`GET /api/collection/rename`). */
export interface CopyNameInfo {
  path: string;
  /** Its file's (or game folder's) name now. */
  name: string;
  /** The name without its extension. */
  stem: string;
  /** Kept on a rename: `.pkg`; empty for a game folder. */
  extension: string;
  folder: boolean;
  /** Its file names (one: a PS4 package is one file). */
  files: string[];
  /** The name Organize gives it, when the copy says what it is. */
  canonical: string | null;
  /** The saved server it is on. */
  server: string | null;
  maxChars: number;
}

export interface CopyRenamed {
  /** Its path now. */
  path: string;
  name: string;
  /** False when it already had this name. */
  changed: boolean;
}

export async function getCopyName(path: string, opts?: RequestOptions): Promise<CopyNameInfo> {
  const o = obj(await request(`/api/collection/rename?path=${q(path)}`, { timeoutMs: SCAN_TIMEOUT_MS, ...opts }));
  return {
    path: s(o.path),
    name: s(o.name),
    stem: s(o.stem),
    extension: s(o.extension),
    folder: o.folder === true,
    files: strings(o.files),
    canonical: typeof o.canonical === "string" && o.canonical ? o.canonical : null,
    server: typeof o.server === "string" && o.server ? o.server : null,
    maxChars: n(o.max_chars) || 120,
  };
}

/** Renames the copy at `path` where it is; `name` is the new name without the extension. */
export async function renameCopy(path: string, name: string, opts?: RequestOptions): Promise<CopyRenamed> {
  const o = obj(
    await request("/api/collection/rename", {
      method: "POST",
      json: { path, name },
      timeoutMs: SCAN_TIMEOUT_MS,
      ...opts,
    }),
  );
  return { path: s(o.path), name: s(o.name), changed: o.changed === true };
}

/** A copy's check (`/api/collection/check`). */
export interface CopyCheck {
  path: string;
  state: "queued" | "running" | "ok" | "problems" | "failed" | "cancelled";
  /** Against the package's own digests, or only read from start to end. */
  method: "package" | "bytes" | "";
  bytesDone: number;
  bytesTotal: number;
  problems: string[];
  damage?: {
    kind: "data" | "truncated" | "structure" | "metadata";
    blocksBad: number;
    blocksTotal: number;
    bytesHave: number;
    bytesNeed: number;
  };
  error?: string;
}

const CHECK_STATES = ["queued", "running", "ok", "problems", "failed", "cancelled"] as const;
const DAMAGE = ["data", "truncated", "structure", "metadata"] as const;

export function parseChecks(v: unknown): CopyCheck[] {
  const out: CopyCheck[] = [];
  for (const x of arr(obj(v).checks)) {
    const o = obj(x);
    const state = CHECK_STATES.find((y) => y === o.state);
    if (!state || !s(o.path)) continue;
    const d = obj(o.damage);
    const kind = DAMAGE.find((y) => y === d.kind);
    out.push({
      path: s(o.path),
      state,
      method: o.method === "package" || o.method === "bytes" ? o.method : "",
      bytesDone: n(o.bytes_done),
      bytesTotal: n(o.bytes_total),
      problems: arr(o.problems).map((p) => s(obj(p).error)),
      ...(kind
        ? { damage: { kind, blocksBad: n(d.blocks_bad), blocksTotal: n(d.blocks_total), bytesHave: n(d.bytes_have), bytesNeed: n(d.bytes_need) } }
        : {}),
      ...(s(o.error) ? { error: s(o.error) } : {}),
    });
  }
  return out;
}

export async function getChecks(opts?: RequestOptions): Promise<CopyCheck[]> {
  return parseChecks(await request("/api/collection/check", opts));
}

/** Checks these copies, one after another on the engine's computer. */
export async function startChecks(paths: string[], opts?: RequestOptions): Promise<CopyCheck[]> {
  return parseChecks(await request("/api/collection/check", { method: "POST", json: { paths }, timeoutMs: SCAN_TIMEOUT_MS, ...opts }));
}

/** Stops one copy's check, or every check. */
export async function cancelChecks(path?: string, opts?: RequestOptions): Promise<CopyCheck[]> {
  return parseChecks(await request("/api/collection/check/cancel", { method: "POST", json: path ? { path } : {}, ...opts }));
}

/** The list as the file to save: CSV, Markdown or JSON text. */
export async function exportCollection(format: "csv" | "md" | "json", addr?: string, baseUrl = ENGINE_URL): Promise<string> {
  return raw(`/api/collection/export?format=${format}${addrPart(addr, false)}`, {}, baseUrl);
}
