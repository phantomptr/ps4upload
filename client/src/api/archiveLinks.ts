/**
 * Lists of download links (engine archive_links): the engine downloads them, unpacks the archives
 * and installs the packages by itself, and every window shows the same lists. Not tried on a PS4
 * yet.
 */
import { request, type RequestOptions } from "./engine";

export type LinkStatus =
  | "waiting"
  | "running"
  | "needs_password"
  | "done"
  | "unverified"
  | "skipped"
  | "failed"
  | "cancelled";

export type LinkListState = "running" | "waiting_console" | "needs_password" | "failed" | "cancelled" | "done";

/** One link. Its address is never in it. */
export interface ListedLink {
  id: string;
  /** The file's name, once its server said it. */
  name: string;
  status: LinkStatus;
  written: number;
  total: number;
  error: string;
  code: string;
  /** Downloaded, used, and deleted again. */
  deleted: boolean;
}

export interface ListedPackage {
  name: string;
  title: string;
  titleId: string;
  kind: "game" | "update" | "addon";
  version: string;
  size: number;
  status: LinkStatus;
  message: string;
  code: string;
  ps4Code: string;
  /** Checks before the install that only warn: `space`, `firmware`. */
  warned: string[];
}

/** An archive, or the packages that came as links of their own (no name). */
export interface LinkUnit {
  id: string;
  name: string;
  status: LinkStatus;
  stage: string;
  doneBytes: number;
  totalBytes: number;
  packages: ListedPackage[];
  error: string;
  code: string;
}

export interface LinkList {
  id: string;
  console: string;
  addedAtMs: number;
  install: boolean;
  folder: string;
  hasFiles: boolean;
  state: LinkListState;
  active: boolean;
  code: string;
  links: ListedLink[];
  units: LinkUnit[];
}

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}
const n = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : 0);
const s = (v: unknown) => (typeof v === "string" ? v : "");
const rows = (v: unknown) => (Array.isArray(v) ? v.map(obj) : []);

export function parseLinkList(v: unknown): LinkList {
  const o = obj(v);
  return {
    id: s(o.id),
    console: s(o.console),
    addedAtMs: n(o.added_at_ms),
    install: o.install === true,
    folder: s(o.folder),
    hasFiles: o.has_files === true,
    state: s(o.state) as LinkListState,
    active: o.active === true,
    code: s(o.code),
    links: rows(o.links).map((l) => ({
      id: s(l.id),
      name: s(l.name),
      status: s(l.status) as LinkStatus,
      written: n(l.written),
      total: n(l.total),
      error: s(l.error),
      code: s(l.code),
      deleted: l.deleted === true,
    })),
    units: rows(o.units).map((u) => ({
      id: s(u.id),
      name: s(u.name),
      status: s(u.status) as LinkStatus,
      stage: s(u.stage),
      doneBytes: n(u.done_bytes),
      totalBytes: n(u.total_bytes),
      error: s(u.error),
      code: s(u.code),
      packages: rows(u.packages).map((p) => ({
        name: s(p.name),
        title: s(p.title),
        titleId: s(p.title_id),
        kind: p.kind === "update" || p.kind === "addon" ? p.kind : "game",
        version: s(p.version),
        size: n(p.size),
        status: s(p.status) as LinkStatus,
        message: s(p.message),
        code: s(p.code),
        ps4Code: s(p.ps4_code),
        warned: Array.isArray(p.warned) ? p.warned.map(s) : [],
      })),
    })),
  };
}

/** The lists of one PS4, or of all. */
export async function getLinkLists(addr?: string, opts?: RequestOptions): Promise<LinkList[]> {
  const v = await request(`/api/archive-links${addr ? `?console=${encodeURIComponent(addr)}` : ""}`, opts);
  return rows(obj(v).lists).map(parseLinkList);
}

export interface NewLinkList {
  links: string[];
  install: boolean;
  keep: boolean;
  /** A folder on the engine's computer; left out, its data folder. */
  folder?: string;
}

export async function addLinkList(addr: string, list: NewLinkList): Promise<LinkList> {
  return parseLinkList(await request("/api/archive-links", { method: "POST", json: { addr, ...list } }));
}

async function press(id: string, what: string, json: unknown): Promise<void> {
  await request(`/api/archive-links/${encodeURIComponent(id)}/${what}`, { method: "POST", json });
}

/** Stops the list, or one link or archive of it. */
export const cancelLinkList = (id: string, item?: string) => press(id, "cancel", { item });
export const retryLinkList = (id: string, item?: string) => press(id, "retry", { item });
/** `remember`: save it for other archives too, unless the archive refuses it. */
export const passwordForLinkList = (id: string, password: string, remember: boolean) =>
  press(id, "password", remember ? { password, remember } : { password });
/** Forgets the list; with `files`, what it downloaded is deleted too. */
export const removeLinkList = (id: string, files: boolean) => press(id, "remove", { files });
