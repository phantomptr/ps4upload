/** PS4Upload Play on a PS4: what is installed there and what this version would install
 *  (the engine's play_app_install.rs). */
import { request } from "./engine";

export interface PlayAppStatus {
  /** The package this version installs: its version and where the PS4 downloads it from. */
  bundled: { version: string; src: string } | null;
  /** The version on the PS4, as the PS4 writes it ("00.08"); null when it is not there. */
  installed: string | null;
  action: "install" | "update" | "none" | "newer_installed" | "unavailable";
}

const ACTIONS: readonly string[] = ["install", "update", "none", "newer_installed", "unavailable"];

/** The engine's answer, checked; null for anything else. */
export function readPlayApp(v: unknown): PlayAppStatus | null {
  const o = v as { title_id?: unknown; action?: unknown; bundled?: unknown; installed?: unknown } | null;
  if (!o || typeof o !== "object" || typeof o.title_id !== "string" || !ACTIONS.includes(String(o.action))) return null;
  const b = o.bundled as { version?: unknown; src?: unknown } | null | undefined;
  const i = o.installed as { version?: unknown } | null | undefined;
  return {
    bundled: b && typeof b.version === "string" && typeof b.src === "string" ? { version: b.version, src: b.src } : null,
    installed: i && typeof i.version === "string" ? i.version : null,
    action: o.action as PlayAppStatus["action"],
  };
}

/** Null when the engine has nothing to say about it. */
export async function playAppStatus(addr: string): Promise<PlayAppStatus | null> {
  return readPlayApp(await request(`/api/play/app/installed?addr=${encodeURIComponent(addr)}`, { quiet: true }));
}

const post = (path: string, body: object) => request(path, { method: "POST", json: body });

export const playAppRemove = (addr: string, deleteData: boolean) => post("/api/play/app/remove", { addr, delete_data: deleteData });
export const playAppOpen = (addr: string) => post("/api/play/app/open", { addr });
