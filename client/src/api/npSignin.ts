/**
 * Offline PlayStation Network sign-in (API.md, "Offline sign-in"): the user's state, fetching the
 * sign-in payload's PS4 build, checking a file, the sign-in (backup first, then the send) and the
 * undo. Not tested on a PS4 yet.
 */
import { request, type RequestOptions } from "./engine";

const q = encodeURIComponent;

/** Fetching downloads a file from the project's releases: longer than a usual call. */
const FETCH_TIMEOUT_MS = 90_000;

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}
const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);
const str = (v: unknown): string => (typeof v === "string" ? v : "");

export interface NpState {
  slot: number;
  userId: number;
  activated: boolean;
  signedIn: boolean;
  onlineId: string;
  /** The date of birth the registry holds ("" when none). */
  dob: string;
  subAccount: number | null;
  files: { authDat: boolean; configDat: boolean; accountDat: boolean; tokenDat: boolean };
  /** The PS4 keeps a backup from before a sign-in: Undo is possible. */
  backup: boolean;
}

export function npStateOf(v: unknown): NpState {
  const j = obj(v);
  const f = obj(j.files);
  return {
    slot: num(j.slot) ?? 0,
    userId: num(j.user_id) ?? 0,
    activated: j.activated === true,
    signedIn: j.signed_in === true,
    onlineId: str(j.online_id),
    dob: str(j.dob),
    subAccount: num(j.sub_account),
    files: { authDat: f.auth_dat === true, configDat: f.config_dat === true, accountDat: f.account_dat === true, tokenDat: f.token_dat === true },
    backup: j.backup === true,
  };
}

/** The offline sign-in is there: shown with its online ID, or its files are with an activated account.
 *  On firmware 5.05 the PS4 leaves the ID empty after the restart though the sign-in works, and the
 *  steps after it never opened. If it did not take after all, Remote Play stays greyed out there,
 *  and that step says so. */
export function signInThere(np: Pick<NpState, "signedIn" | "activated" | "files">): boolean {
  return np.signedIn || (np.activated && np.files.authDat && np.files.configDat);
}

export async function npState(addr: string, slot: number, opts?: RequestOptions): Promise<NpState> {
  return npStateOf(await request(`/api/ps4/np/state?addr=${q(addr)}&slot=${slot}`, opts));
}

export type WrongWhy = "ps5_build" | "outdated";

export interface NpFileInfo {
  file: string;
  size: number;
  sha256: string;
  elf: boolean;
  /** The build this was written against (1.4's PS4 build). */
  knownGood: boolean;
  /** A build that must not go to a PS4, or null. */
  wrong: { version: string | null; why: WrongWhy } | null;
}

export function fileInfoOf(v: unknown): NpFileInfo {
  const j = obj(v);
  const w = j.wrong && typeof j.wrong === "object" ? obj(j.wrong) : null;
  return {
    file: str(j.file),
    size: num(j.size) ?? 0,
    sha256: str(j.sha256),
    elf: j.elf === true,
    knownGood: j.known_good === true,
    wrong: w ? { version: typeof w.version === "string" ? w.version : null, why: w.why === "outdated" ? "outdated" : "ps5_build" } : null,
  };
}

export interface NpFetched {
  tag: string;
  path: string;
  info: NpFileInfo;
}

/** The newest release's PS4 build, downloaded and kept under Payloads › sources. */
export async function npFetch(opts?: RequestOptions): Promise<NpFetched> {
  const j = obj(await request("/api/ps4/np/fetch", { method: "POST", json: {}, timeoutMs: FETCH_TIMEOUT_MS, ...opts }));
  return { tag: str(j.tag), path: str(j.path), info: fileInfoOf(j.info) };
}

/** What a .elf on this computer is (for "Use a file instead…"). */
export async function npCheck(path: string, opts?: RequestOptions): Promise<NpFileInfo> {
  return fileInfoOf(await request("/api/ps4/np/check", { method: "POST", json: { path }, ...opts }));
}

export interface NpSignedIn {
  backupCreated: boolean;
  /** The copy of the backup on this computer ("" when none was made). */
  copy: string;
  bytes: number;
}

/** The PS4 keeps a backup of what changes, then the file goes to the ELF loader. */
export async function npSignin(addr: string, slot: number, path: string, port: number | null, opts?: RequestOptions): Promise<NpSignedIn> {
  const j = obj(
    await request("/api/ps4/np/signin", {
      method: "POST",
      json: { addr, slot, path, ...(port ? { port } : {}) },
      ...opts,
    }),
  );
  const b = obj(j.backup);
  return { backupCreated: b.created === true, copy: str(b.copy), bytes: num(obj(j.sent).bytes) ?? 0 };
}

export interface NpRestored {
  written: number;
  skipped: number;
}

/** The user using the PS4 now: their registry slot (0 when nobody is, or they are not found). */
export async function foregroundSlot(addr: string, opts?: RequestOptions): Promise<number> {
  const j = obj(await request(`/api/ps4/rp/readiness?addr=${q(addr)}`, opts));
  const s = num(j.slot);
  return s !== null && s > 0 ? s : 0;
}

/** Puts back what the PS4's backup holds. */
export async function npRestore(addr: string, slot: number, opts?: RequestOptions): Promise<NpRestored> {
  const j = obj(await request("/api/ps4/np/restore", { method: "POST", json: { addr, slot }, ...opts }));
  return { written: num(j.written) ?? 0, skipped: num(j.skipped) ?? 0 };
}
