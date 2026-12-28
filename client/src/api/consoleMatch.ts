/** Match another PS4 (/api/ps4/match): what one PS4 has that another does not, and copying saves.
 *  A game goes on the other PS4's install queue instead (`addToQueue`). Not tested on a PS4 yet. */
import { request, type RequestOptions } from "./engine";

export type PackageKind = "game" | "update" | "addon";

export interface MatchPart {
  /** What the queue installs it from: `ps4://<address>/user/app/...`. */
  src: string;
  kind: PackageKind;
  title: string;
  version: string;
  size: number;
}

export interface MatchGame {
  titleId: string;
  name: string;
  /** It can be copied; else it has to be installed again (`why`). */
  copy: boolean;
  why: string;
  size: number;
  /** In the order they are installed in. */
  parts: MatchPart[];
  /** Its updates and add-ons that can't be copied with it. */
  leftOut: number;
}

export interface MatchSave {
  titleId: string;
  /** The user's folder on this PS4. */
  user: string;
  state: "copy" | "first_save" | "no_user";
  slots: string[];
  size: number;
}

export interface MatchResult {
  /** The other PS4's room for games; null when it couldn't be read. */
  free: number | null;
  /** The USB drives plugged into the other PS4. */
  usb: string[];
  games: MatchGame[];
  /** `toUser`: the folder of the user with the same account on the other PS4. */
  users: { user: string; name: string; toUser: string | null; toName: string | null }[];
  saves: MatchSave[];
}

const obj = (v: unknown): Record<string, unknown> => (v && typeof v === "object" ? (v as Record<string, unknown>) : {});
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const text = (v: unknown): string => (typeof v === "string" ? v : "");
const num = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? v : 0);
const texts = (v: unknown): string[] => list(v).filter((x): x is string => typeof x === "string");

export function parseMatch(v: unknown): MatchResult {
  const o = obj(v);
  return {
    free: typeof o.free_bytes === "number" ? o.free_bytes : null,
    usb: texts(o.usb),
    games: list(o.games).map((x) => {
      const g = obj(x);
      const parts = list(g.packages).map((y): MatchPart => {
        const p = obj(y);
        const kind = p.kind === "update" || p.kind === "addon" ? p.kind : "game";
        return { src: text(p.src), kind, title: text(p.title), version: text(p.version), size: num(p.size) };
      });
      return {
        titleId: text(g.title_id),
        name: text(g.name) || text(g.title_id),
        copy: g.state === "copy" && parts.length > 0,
        why: text(g.why),
        size: num(g.size),
        parts,
        leftOut: list(g.left_out).length,
      };
    }),
    users: list(o.users).map((x) => {
      const u = obj(x);
      const toUser = text(u.to_user) || null;
      return { user: text(u.user), name: text(u.name) || text(u.user), toUser, toName: toUser && (text(u.to_name) || toUser) };
    }),
    saves: list(o.saves).map((x) => {
      const s = obj(x);
      const state = s.state === "copy" || s.state === "first_save" ? s.state : "no_user";
      return { titleId: text(s.title_id), user: text(s.user), state, slots: texts(s.slots), size: num(s.size) };
    }),
  };
}

/** Compares the PS4 `addr` with the PS4 `to`. Reads both, changes nothing. */
export async function compareConsoles(addr: string, to: string, opts?: RequestOptions): Promise<MatchResult> {
  const url = `/api/ps4/match?addr=${encodeURIComponent(addr)}&to=${encodeURIComponent(to)}`;
  // It reads the start of every package that is missing.
  return parseMatch(await request(url, { timeoutMs: 300000, ...opts }));
}

/** Copies one user's save of a game to the user with the same account on `to`, or onto the USB
 *  drive `usb` there. Only what is not there; its transfers' ids. */
export async function copyMissingSave(
  addr: string,
  to: string,
  save: Pick<MatchSave, "titleId" | "user">,
  usb?: string,
  opts?: RequestOptions,
): Promise<string[]> {
  const json = { addr, to, title_id: save.titleId, user: save.user, ...(usb ? { usb } : {}) };
  const url = usb ? "/api/ps4/match/saves/usb" : "/api/ps4/match/saves";
  return texts(obj(await request(url, { method: "POST", json, timeoutMs: 600000, ...opts })).transfers);
}
