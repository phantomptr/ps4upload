/**
 * The install list: packages installed one at a time, in order. Everything here is pure (the
 * runner that calls the engine is in state/installQueue.ts); lib/install.test.ts covers it.
 */
import {
  EngineError,
  type InstallStarted,
  type InstallStatus,
  type PackageType,
} from "../api/engine";
import { explainError, explainInstallCode, type PlainError } from "./errorText";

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
  id: string;
  addr: string;
  source: InstallSource;
  /** On this computer or on the PS4, per `source`. */
  path: string;
  name: string;
  state: InstallRowState;
  contentId: string;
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
  /** Uninstall the title first (the person asked to install it again). */
  reinstall: boolean;
  /** Status calls that failed in a row. */
  pollFailures: number;
  problem?: InstallProblem;
}

export interface InstallQueueState {
  items: InstallItem[];
}

/** Status calls that may fail in a row (2 s apart) before the install counts as lost. */
export const MAX_POLL_FAILURES = 15;

/** The PS4's codes for "this is already installed". */
const ALREADY_CODES: ReadonlySet<string> = new Set([
  "0x80990088",
  "0x80990015",
]);

export function isAlreadyInstalledCode(code: string | undefined): boolean {
  if (!code) return false;
  const c = code.trim().toLowerCase();
  return ALREADY_CODES.has(c.startsWith("0x") ? c : `0x${c}`);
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

/** What a failed start (stream or install from the PS4) means: "already" installed, or a
 *  problem to show. */
export function startFailure(err: unknown): "already" | InstallProblem {
  if (err instanceof EngineError && err.kind === "http") {
    switch (err.reason) {
      case "refused":
        if (isAlreadyInstalledCode(err.code)) return "already";
        return err.code
          ? toProblem(explainInstallCode(err.code))
          : toProblem({ key: "install_err_refused_no_code", details: "" });
      case "not_a_package":
        return { key: "install_err_not_a_package" };
      case "unsupported":
        // The engine's own check of the package; an older helper says unsupported too, but
        // only with a 502 (its answer passed through).
        return err.status === 400
          ? { key: "install_err_unsupported" }
          : { key: "err_unsupported" };
    }
  }
  return toProblem(explainError(err));
}

/** The PS4 finished: it has the whole package. */
export function statusDone(s: InstallStatus): boolean {
  return s.length > 0 && s.transferred >= s.length;
}

let nextId = 0;

/** New waiting rows for `paths` (on this computer or on the PS4). */
export function newItems(
  addr: string,
  source: InstallSource,
  paths: string[],
): InstallItem[] {
  return paths.map((path) => {
    const name = packageName(path);
    nextId += 1;
    return {
      id: `i${Date.now().toString(36)}-${nextId}`,
      addr,
      source,
      path,
      name,
      state: "waiting",
      contentId: "",
      titleId: titleIdFromName(name),
      type: null,
      patch: false,
      size: 0,
      transferred: 0,
      length: 0,
      restSec: 0,
      preparing: false,
      reinstall: false,
      pollFailures: 0,
    };
  });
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

export function isBusy(item: InstallItem): boolean {
  return (
    item.state === "uninstalling" ||
    item.state === "starting" ||
    item.state === "installing"
  );
}

/** The next row to work on: the first waiting one, unless one is being worked on. */
export function nextToRun(items: InstallItem[]): InstallItem | null {
  if (items.some(isBusy)) return null;
  return items.find((i) => i.state === "waiting") ?? null;
}

export type InstallAction =
  | { type: "add"; items: InstallItem[] }
  | { type: "remove"; id: string }
  | { type: "clear_finished" }
  | { type: "reinstall"; id: string }
  | { type: "uninstalling"; id: string }
  | { type: "starting"; id: string }
  | { type: "started"; id: string; info: InstallStarted }
  | { type: "progress"; id: string; status: InstallStatus }
  | { type: "poll_failed"; id: string; problem: InstallProblem }
  | { type: "already"; id: string; titleId?: string }
  | { type: "failed"; id: string; problem: InstallProblem };

function update(
  state: InstallQueueState,
  id: string,
  fn: (item: InstallItem) => InstallItem,
): InstallQueueState {
  let changed = false;
  const items = state.items.map((i) => {
    if (i.id !== id) return i;
    changed = true;
    return fn(i);
  });
  return changed ? { items } : state;
}

export function installReducer(
  state: InstallQueueState,
  action: InstallAction,
): InstallQueueState {
  switch (action.type) {
    case "add":
      return { items: [...state.items, ...action.items] };
    case "remove": {
      const item = state.items.find((i) => i.id === action.id);
      if (!item || !canRemove(item)) return state;
      return { items: state.items.filter((i) => i.id !== action.id) };
    }
    case "clear_finished":
      return { items: state.items.filter((i) => i.state !== "done") };
    case "reinstall":
      return update(state, action.id, (i) =>
        i.state === "already" && i.titleId
          ? {
              ...i,
              state: "waiting",
              reinstall: true,
              problem: undefined,
              pollFailures: 0,
            }
          : i,
      );
    case "uninstalling":
      return update(state, action.id, (i) => ({
        ...i,
        state: "uninstalling",
        problem: undefined,
      }));
    case "starting":
      return update(state, action.id, (i) => ({
        ...i,
        state: "starting",
        problem: undefined,
      }));
    case "started": {
      const info = action.info;
      return update(state, action.id, (i) => ({
        ...i,
        state: "installing",
        task: info.task,
        contentId: info.contentId || i.contentId,
        titleId: info.titleId || i.titleId,
        type: info.type,
        patch: info.patch,
        size: info.size || i.size,
        transferred: 0,
        length: 0,
        pollFailures: 0,
        reinstall: false,
      }));
    }
    case "progress": {
      const s = action.status;
      return update(state, action.id, (i) => {
        if (i.state !== "installing") return i;
        const base = {
          ...i,
          transferred: s.transferred,
          length: s.length,
          restSec: s.restSec,
          preparing: s.preparing,
          pollFailures: 0,
          problem: undefined,
        };
        if (!isOkCode(s.error)) {
          return {
            ...base,
            state: "failed",
            problem: toProblem(explainInstallCode(s.error, "install_failed_code")),
          };
        }
        if (statusDone(s)) return { ...base, state: "done" };
        return base;
      });
    }
    case "poll_failed":
      return update(state, action.id, (i) => {
        if (i.state !== "installing") return i;
        const pollFailures = i.pollFailures + 1;
        if (pollFailures >= MAX_POLL_FAILURES) {
          return {
            ...i,
            pollFailures,
            state: "failed",
            problem: { key: "install_err_lost", also: action.problem.key },
          };
        }
        return { ...i, pollFailures, problem: action.problem };
      });
    case "already":
      return update(state, action.id, (i) => ({
        ...i,
        state: "already",
        reinstall: false,
        problem: undefined,
        // The engine's title ID (read from the package) beats the guess from the file name.
        titleId: action.titleId || i.titleId,
      }));
    case "failed":
      return update(state, action.id, (i) => ({
        ...i,
        state: "failed",
        reinstall: false,
        problem: action.problem,
      }));
  }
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
