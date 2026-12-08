/**
 * Managing the PS4's users (API.md, "Users"): rename, a picture with an undo, delete (Settings ›
 * Experimental). Adding a user is done on the PS4. Not tested on a PS4 yet.
 */
import { request, type RequestOptions } from "./engine";

const q = encodeURIComponent;

/** Reading the old picture files and writing the new ones takes a moment. */
const AVATAR_TIMEOUT_MS = 120_000;

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}
const num = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? v : 0);
const str = (v: unknown): string => (typeof v === "string" ? v : "");

/** The same rule the engine and the helper apply: 1-16 printable ASCII, no quote or backslash,
 * no space at either end. */
export function userNameOk(n: string): boolean {
  return n.length > 0 && n.length <= 16 && /^[\x20-\x7e]+$/.test(n) && !/["\\]/.test(n) && n.trim() === n;
}

export async function renameUser(addr: string, slot: number, userId: number, name: string, opts?: RequestOptions): Promise<string> {
  const j = obj(await request("/api/ps4/users/rename", { method: "POST", json: { addr, slot, user_id: userId, name }, ...opts }));
  return str(j.after);
}

export async function deleteUser(addr: string, slot: number, userId: number, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/users/delete", { method: "POST", json: { addr, slot, user_id: userId }, ...opts });
}

export interface AvatarApplied {
  files: string[];
  backup: string;
}

/** A file as base64 (no "data:" prefix). */
export async function fileToBase64(f: Blob): Promise<string> {
  const bytes = new Uint8Array(await f.arrayBuffer());
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

export async function applyAvatar(
  addr: string,
  userId: number,
  imageBase64: string,
  fit: boolean,
  name: string,
  opts?: RequestOptions,
): Promise<AvatarApplied> {
  const j = obj(
    await request("/api/ps4/users/avatar", {
      method: "POST",
      json: { addr, user_id: userId, image_base64: imageBase64, mode: fit ? "fit" : "crop", name },
      timeoutMs: AVATAR_TIMEOUT_MS,
      ...opts,
    }),
  );
  return { files: Array.isArray(j.files) ? j.files.filter((f): f is string => typeof f === "string") : [], backup: str(j.backup) };
}

export interface AvatarBackup {
  name: string;
  userId: number;
  files: string[];
  takenUnixMs: number;
}

export function avatarBackupsOf(v: unknown): AvatarBackup[] {
  const list = obj(v).backups;
  return (Array.isArray(list) ? list : [])
    .map((b) => {
      const o = obj(b);
      return {
        name: str(o.name),
        userId: num(o.user_id),
        files: Array.isArray(o.files) ? o.files.filter((f): f is string => typeof f === "string") : [],
        takenUnixMs: num(o.taken_unix_ms),
      };
    })
    .filter((b) => b.name);
}

export async function listAvatarBackups(addr: string, opts?: RequestOptions): Promise<AvatarBackup[]> {
  return avatarBackupsOf(await request(`/api/ps4/users/avatar/backups?addr=${q(addr)}`, opts));
}

/** The user using the PS4 now: their registry slot (0 when nobody is or they are not found). */
export async function foregroundSlot(addr: string, opts?: RequestOptions): Promise<number> {
  const s = num(obj(await request(`/api/ps4/rp/readiness?addr=${q(addr)}`, opts)).slot);
  return s > 0 ? s : 0;
}

export async function restoreAvatar(addr: string, backup: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/users/avatar/restore", { method: "POST", json: { addr, backup }, timeoutMs: AVATAR_TIMEOUT_MS, ...opts });
}
