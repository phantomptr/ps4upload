/**
 * The install list: packages installed one at a time, in order, by the engine's queue (every app
 * using the engine sees the same list, and it outlasts a restart). Everything here is pure: the
 * store that reads the queue is state/installQueue.ts; lib/install.test.ts covers this.
 */
import type { PackageType, QueueItem } from "../api/engine";
import { explainInstallCode, explainReason, installCodeKey, type PlainError, partName } from "./errorText";
import type { Lately } from "./slowHint";

/** Where the package is: on this computer (Stream & install) or already on the PS4. */
export type InstallSource = "computer" | "console";

export type InstallRowState =
  | "waiting"
  | "uninstalling"
  | "starting"
  | "installing"
  | "done"
  | "already"
  | "failed";

/** What went wrong, as i18n keys: `key` with `params`, then `also` when there is more to say,
 *  and the raw code on a details line. */
export interface InstallProblem {
  key: string;
  params?: Record<string, string | number>;
  also?: string;
  details?: string;
}

/** A plain-words error as a row's problem (no empty fields). */
export function toProblem(p: PlainError, also?: string): InstallProblem {
  const out: InstallProblem = { key: p.key };
  if (p.params) out.params = p.params;
  if (also) out.also = also;
  if (p.details) out.details = p.details;
  return out;
}

export interface InstallItem {
  /** The engine's queue item. */
  id: string;
  addr: string;
  source: InstallSource;
  /** On this computer or on the PS4, per `source`. */
  path: string;
  name: string;
  state: InstallRowState;
  /** Paused on the engine's queue (by an assistant or another app): it waits until resumed. */
  paused: boolean;
  contentId: string;
  /** Paused because the game it belongs to did not install (the engine puts it back in line once
   *  the game is there). */
  waitsForGame: boolean;
  /** From the PS4's answer, or from the file name until then ("" when neither says). */
  titleId: string;
  type: PackageType | null;
  patch: boolean;
  size: number;
  task?: string;
  transferred: number;
  length: number;
  restSec: number;
  preparing: boolean;
  /** How fast the PS4 fetched it from this computer lately, where a cause can be named. */
  lately: Lately | null;
  /** Uninstall the title first (the person asked to install it again). */
  reinstall: boolean;
  /** Asked to install over the game the PS4 has. */
  over: boolean;
  /** A package in parts on the PS4: how many (0: one file, or not known). */
  parts: number;
  problem?: InstallProblem;
}

/** The PS4's code for "this is already installed". Not 0x80990015: that is an earlier download of
 *  the package on the PS4's list, and uninstalling the game does not help then. */
const ALREADY_CODE = "0x80990088";

export function isAlreadyInstalledCode(code: string | undefined): boolean {
  if (!code) return false;
  const c = code.trim().toLowerCase();
  return (c.startsWith("0x") ? c : `0x${c}`) === ALREADY_CODE;
}

/** A status error code that means nothing went wrong. */
export function isOkCode(code: string): boolean {
  const c = code.trim().toLowerCase();
  return c === "" || /^(0x)?0+$/.test(c);
}

export function isPackagePath(path: string): boolean {
  return /\.pkg$/i.test(path.trim());
}

/** An http(s) link to a package (Install from a link: the PS4 downloads it from there). */
export function isPackageLink(text: string): boolean {
  const t = text.trim();
  if (!/^https?:\/\/[^\s/]+\/\S/i.test(t)) return false;
  try {
    new URL(t);
    return true;
  } catch {
    return false;
  }
}

/** A link's file name: the last part of its path, decoded, without the query. */
export function linkName(url: string): string {
  try {
    const last = new URL(url.trim()).pathname.replace(/\/+$/, "").split("/").pop() ?? "";
    return decodeURIComponent(last) || url;
  } catch {
    return url;
  }
}

/** The file's name from a path on Windows, macOS, Linux or the PS4, or from a link. */
export function packageName(path: string): string {
  if (isPackageLink(path)) return linkName(path);
  const trimmed = path.replace(/[\\/]+$/, "");
  const i = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  return i >= 0 ? trimmed.slice(i + 1) : trimmed;
}

/** The title ID in a file name that carries the package's content ID
 *  (UP0001-CUSA01234_00-ABCDEFGHIJKLMNOP.pkg), else "". */
export function titleIdFromName(name: string): string {
  const m = /[A-Z]{2}\d{4}-([A-Z]{4}\d{5})_\d{2}-[A-Z0-9]{16}/i.exec(name);
  return m ? m[1].toUpperCase() : "";
}

/** The i18n key of the package's kind in words: game, update or add-on ("" when unknown). */
export function packageKindKey(
  type: PackageType | null,
  patch: boolean,
): string {
  if (type === "PS4DP" || (type === "PS4GD" && patch))
    return "install_kind_update";
  if (type === "PS4AC" || type === "PS4AL") return "install_kind_addon";
  if (type === "PS4GD") return "install_kind_game";
  return "";
}

const PACKAGE_TYPES: readonly string[] = ["PS4GD", "PS4AC", "PS4AL", "PS4DP"];

function text(v: unknown): string {
  return typeof v === "string" ? v : typeof v === "number" ? String(v) : "";
}

function count(v: unknown): number {
  const n = typeof v === "string" ? Number(v) : v;
  return typeof n === "number" && Number.isFinite(n) ? n : 0;
}

/** The part a refusal of a package in parts is about: what follows the first ": " of the engine's
 *  words (its file name, which may have one too). */

/** What to do about a code this app has no words for: more than the bare code. */
const unknownCode = (code: string) => (installCodeKey(code) ? undefined : "install_err_unknown_code");

/** A package installed on another PS4 (Match another PS4): it never replaces what is there. */
export function isFromPs4(path: string): boolean {
  return path.startsWith("ps4://");
}

/** The engine's code for an update or add-on that waits because its game did not install. */
export const GAME_NOT_INSTALLED = "game_not_installed";

/** A package that can go to the PS4 as a file first and be installed from there: one file on this
 *  computer or a network source. (A link, another PS4's game and a package in parts cannot.) */
export function canCopyFirst(path: string): boolean {
  return isPackagePath(path) && !isPackageLink(path) && !isFromPs4(path) && !/_0+\.pkg$/i.test(path);
}

/** Why an install item ended badly, or waits, in words. */
export function queueProblem(item: Pick<QueueItem, "status" | "code" | "ps4Code" | "error" | "request">): InstallProblem | undefined {
  const code = item.code ?? "";
  const ps4 = item.ps4Code ?? "";
  switch (item.status) {
    case "interrupted":
      return { key: "queue_err_install_interrupted" };
    case "cancelled":
      return { key: "err_cancelled" };
    case "paused":
      return code === GAME_NOT_INSTALLED ? { key: "install_waits_game" } : undefined;
    case "failed":
      break;
    default:
      return undefined;
  }
  switch (code) {
    case "already_installed":
      return { key: "install_state_already" };
    case "later_part":
      return { key: "pkg_later_part_alone" };
    case "part_missing":
    case "part_size":
    case "part_foreign":
      return { key: `pkg_${code}`, params: { file: partName(item.error ?? "") } };
    case "exists":
      if (isFromPs4(text(item.request.src))) return { key: "install_state_already" };
      break;
    case "install_failed":
      return toProblem(explainInstallCode(ps4, "install_failed_code"), unknownCode(ps4));
    case "install_lost":
      return { key: "install_err_lost" };
    case "uninstall_failed": {
      const why = ps4 ? explainInstallCode(ps4) : explainReason(undefined, item.error ?? "");
      return toProblem(
        { key: "install_err_uninstall", details: why.details || item.error || "" },
        why.params ? undefined : why.key,
      );
    }
    case "refused":
      return ps4 ? toProblem(explainInstallCode(ps4), unknownCode(ps4)) : { key: "install_err_refused_no_code" };
    case "not_a_package":
      return { key: "install_err_not_a_package" };
    case "unsupported":
      return { key: "install_err_unsupported" };
  }
  return toProblem(explainReason(code || undefined, item.error ?? "", ps4 || undefined));
}

/** An install item of the engine's queue as a row of the list. */
export function fromQueueItem(item: QueueItem): InstallItem {
  const src = text(item.request.src);
  const path = src || text(item.request.path);
  // On another PS4 every game is an "app.pkg": the label says which.
  const name = (isFromPs4(path) ? item.label : "") || packageName(path) || item.label;
  const info = item.info;
  const progress = item.progress;
  let state: InstallRowState;
  switch (item.status) {
    case "queued":
    case "paused":
      state = "waiting";
      break;
    case "running":
      state =
        item.phase === "uninstalling" ? "uninstalling" : item.phase === "installing" ? "installing" : "starting";
      break;
    case "done":
      state = "done";
      break;
    default:
      // ("already" offers to uninstall what is there or install over it.)
      state = item.status === "failed" && item.code === "already_installed" && !isFromPs4(path) ? "already" : "failed";
  }
  const contentId = text(info.content_id);
  const type = text(info.type);
  return {
    id: item.id,
    addr: item.addr,
    source: src ? "computer" : "console",
    path,
    name,
    state,
    paused: item.status === "paused",
    waitsForGame: item.status === "paused" && item.code === GAME_NOT_INSTALLED,
    contentId,
    titleId:
      item.titleId || text(info.title_id) || (contentId.length >= 16 ? contentId.slice(7, 16) : "") || titleIdFromName(name),
    type: PACKAGE_TYPES.includes(type) ? (type as PackageType) : null,
    patch: info.patch === true || info.patch === "1",
    size: count(info.size),
    task: item.job,
    transferred: count(progress.transferred),
    length: count(progress.length),
    restSec: count(progress.rest_sec),
    preparing: progress.preparing === true,
    lately: latelyOf(progress.lately),
    reinstall: !!item.uninstallFirst,
    over: item.request.over === true,
    parts: count(info.parts),
    problem: state === "already" ? undefined : queueProblem(item),
  };
}

function latelyOf(v: unknown): Lately | null {
  const l = v as { bytes_per_sec?: unknown; reading?: unknown } | null | undefined;
  const bytesPerSec = count(l?.bytes_per_sec);
  return bytesPerSec > 0 ? { bytesPerSec, reading: l?.reading === true } : null;
}

/** Rows that can be removed from the list: not being worked on. */
export function canRemove(item: InstallItem): boolean {
  return (
    item.state === "waiting" ||
    item.state === "done" ||
    item.state === "already" ||
    item.state === "failed"
  );
}

/** A package the PS4 refused as already installed can be tried over the game there: a whole game,
 *  as far as is known, that was not tried that way yet. */
export function canInstallOver(item: InstallItem): boolean {
  return item.state === "already" && !item.over && !item.patch && (item.type === null || item.type === "PS4GD");
}

export function isBusy(item: InstallItem): boolean {
  return (
    item.state === "uninstalling" ||
    item.state === "starting" ||
    item.state === "installing"
  );
}

/** Whether the row has a bar: working, done, or failed with something sent before it did. */
export function showsBar(item: InstallItem): boolean {
  return isBusy(item) || item.state === "done" || (item.state === "failed" && item.transferred > 0 && item.length > 0);
}

/** Whether this package is on the list for that PS4 now, still to install: one that failed or ended
 *  can be asked for again. */
export function isInstalling(items: readonly InstallItem[], addr: string | null, path: string | undefined): boolean {
  return items.some((i) => i.addr === addr && i.path === path && (i.state === "waiting" || isBusy(i)));
}

/** Counts for the summary line. */
export function installSummary(items: InstallItem[]): {
  waiting: number;
  busy: number;
  done: number;
  failed: number;
} {
  let waiting = 0;
  let busy = 0;
  let done = 0;
  let failed = 0;
  for (const i of items) {
    if (i.state === "waiting") waiting++;
    else if (isBusy(i)) busy++;
    else if (i.state === "done") done++;
    else if (i.state === "failed") failed++;
  }
  return { waiting, busy, done, failed };
}
