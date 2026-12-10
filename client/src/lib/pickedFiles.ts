/**
 * Files picked on a phone, made into real paths the engine (running in the app) can open.
 *
 * A computer's file window gives paths, which pass through untouched. A phone's does not:
 * - Android gives `content://` addresses. Each is copied, piece by piece, into the app's cache
 *   folder (the app's `picked_stage` command, src-tauri/src/picked_files.rs) while a bar shows how
 *   far it got; the copy's path is what the screens use.
 * - iOS copies the picked file into the app's temporary Inbox folder itself and gives a `file://`
 *   address of the copy, which only needs turning into a path.
 *
 * A copy goes once its job no longer needs it ({@link releaseCopy}, {@link releaseAfterTransfer},
 * {@link watchInstallCopies}); the app removes any left at its next start, except those the
 * engine's queue still has to read.
 */
import { create } from "zustand";
import { listTransfers, type Transfer } from "../api/engine";
import type { InstallItem } from "./install";

export type PickedKind = "content" | "fileUrl" | "path";

/** What the file window gave: an Android `content://` address, a `file://` address, or a path. */
export function pickedKind(s: string): PickedKind {
  if (/^content:\/\//i.test(s)) return "content";
  if (/^file:\/\//i.test(s)) return "fileUrl";
  return "path";
}

/** A `file://` address as a path (percent escapes decoded); anything else as it is. */
export function fileUrlToPath(s: string): string {
  if (pickedKind(s) !== "fileUrl") return s;
  try {
    return decodeURIComponent(new URL(s).pathname);
  } catch {
    return s;
  }
}

/** A copy iOS made for its file sheet (inside a `<bundle>-Inbox` folder). */
export function isInboxCopy(path: string): boolean {
  return /\/[^/]*-Inbox\/[^/]+$/.test(path);
}

/** Running in the phone app (Android, iPhone, iPad). */
export function isPhoneApp(): boolean {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return false;
  const ua = navigator.userAgent;
  if (/Android|iPhone|iPad|iPod/i.test(ua)) return true;
  // An iPad asks for the desktop site by default: a "Mac" that takes touches.
  return /Macintosh/.test(ua) && navigator.maxTouchPoints > 1;
}

// ------------------------------------------------------------------ progress, for the bar

export interface Preparing {
  job: string;
  /** The file's name once the phone said it; "" before. */
  name: string;
  done: number;
  total: number;
  /** Which of the picked files this is (1-based), and how many there are. */
  index: number;
  count: number;
}

/** Why a copy failed: an i18n key and its values. */
export interface PickedProblem {
  key: "picked_no_room" | "picked_failed";
  error: string;
}

interface PickedStore {
  preparing: Preparing | null;
  problem: PickedProblem | null;
  dismiss: () => void;
}

export const usePickedFiles = create<PickedStore>((set) => ({
  preparing: null,
  problem: null,
  dismiss: () => set({ problem: null }),
}));

/** The copy in progress stops (and whatever was picked with it is not copied either). */
let stopAsked = false;

export async function cancelPreparing(deps: Deps = defaultDeps): Promise<void> {
  const p = usePickedFiles.getState().preparing;
  if (!p) return;
  stopAsked = true;
  await deps.invoke("picked_cancel", { job: p.job }).catch(() => {});
}

// ------------------------------------------------------------------ copies

/** Paths that are copies this app made of a picked file. */
const copies = new Set<string>();

/** A copy the Android app made (`<app cache>/picked/<job>/<name>`, picked_files.rs). */
export function isPickedCopy(path: string): boolean {
  return /\/cache\/picked\/[A-Za-z0-9-]{1,64}\/[^/]+$/.test(path);
}

/**
 * True when `path` is a copy of a picked file (it goes once its job is over). In the phone app
 * a copy is also known by where it is: the engine's queue is kept over a restart, so a package
 * that waited in it is still a copy after the app was closed and opened again, when this page
 * no longer remembers making it. (The app removes a file only if it really is one of its copies.)
 */
export function isPhoneCopy(path: string): boolean {
  return copies.has(path) || ((isPickedCopy(path) || isInboxCopy(path)) && isPhoneApp());
}

/** What the app gives this module; tests pass their own. */
export interface Deps {
  invoke: <T>(cmd: string, args: Record<string, unknown>) => Promise<T>;
  listen: <T>(event: string, cb: (payload: T) => void) => Promise<() => void>;
}

const defaultDeps: Deps = {
  invoke: async (cmd, args) => (await import("@tauri-apps/api/core")).invoke(cmd, args),
  listen: async (event, cb) => {
    const { listen } = await import("@tauri-apps/api/event");
    return listen(event, (e) => cb(e.payload as never));
  },
};

interface Staged {
  path: string;
  name: string;
  size: number;
  skipped: boolean;
}

interface ProgressEvent {
  job: string;
  name: string;
  done: number;
  total: number;
}

let jobSeq = 0;
function newJob(): string {
  jobSeq += 1;
  return `${Date.now().toString(36)}-${jobSeq}`;
}

/** The app's error text as a problem the bar can say. */
export function problemOf(e: unknown): PickedProblem {
  const text = e instanceof Error ? e.message : String(e);
  if (text.startsWith("no_room")) return { key: "picked_no_room", error: text.replace(/^no_room:\s*/, "") };
  return { key: "picked_failed", error: text.replace(/^copy_failed:\s*/, "") };
}

/**
 * What the file window gave, as paths the engine can open. Paths come back as they are (a
 * computer: nothing else happens). `accept` (extensions, lower case, no dot) skips an Android
 * file of another kind before it is copied: its name comes back in its place, not a path, so a
 * caller that checks the extension sees it as one to skip. A copy that failed or was stopped is
 * left out (the bar says why).
 */
export async function toLocalPaths(
  picked: string[],
  opts: { accept?: string[] } = {},
  deps: Deps = defaultDeps,
): Promise<string[]> {
  if (picked.every((p) => pickedKind(p) === "path")) return picked;
  const out: string[] = [];
  const content = picked.filter((p) => pickedKind(p) === "content");
  let index = 0;
  stopAsked = false;
  // A new pick: an earlier failure is old news.
  if (content.length > 0) usePickedFiles.setState({ problem: null });
  for (const p of picked) {
    const kind = pickedKind(p);
    if (kind === "path") {
      out.push(p);
      continue;
    }
    if (kind === "fileUrl") {
      const path = fileUrlToPath(p);
      if (isInboxCopy(path)) copies.add(path);
      out.push(path);
      continue;
    }
    if (stopAsked) continue;
    index += 1;
    const job = newJob();
    usePickedFiles.setState({
      preparing: { job, name: "", done: 0, total: 0, index, count: content.length },
    });
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await deps
        .listen<ProgressEvent>("picked-progress", (ev) => {
          if (ev.job !== job) return;
          usePickedFiles.setState((s) =>
            s.preparing?.job === job
              ? { preparing: { ...s.preparing, name: ev.name, done: ev.done, total: ev.total } }
              : {},
          );
        })
        .catch(() => undefined);
      const r = await deps.invoke<Staged>("picked_stage", { uri: p, job, accept: opts.accept ?? [] });
      if (r.skipped) {
        out.push(r.name);
      } else {
        copies.add(r.path);
        out.push(r.path);
      }
    } catch (e) {
      const text = e instanceof Error ? e.message : String(e);
      if (text === "cancelled" || stopAsked) {
        stopAsked = true;
      } else {
        usePickedFiles.setState({ problem: problemOf(e) });
      }
    } finally {
      unlisten?.();
    }
  }
  usePickedFiles.setState({ preparing: null });
  return out;
}

/** Remove the copy `path` (nothing happens for a path that is not one). */
export function releaseCopy(path: string, deps: Deps = defaultDeps): void {
  if (!isPhoneCopy(path)) return;
  copies.delete(path);
  void deps.invoke("picked_release", { path }).catch(() => {});
}

// ------------------------------------------------------------------ uploads

const TRANSFER_POLL_MS = 3000;
/** Transfer id → the copy it reads. */
const transferHolds = new Map<string, string>();
let transferTimer: ReturnType<typeof setTimeout> | null = null;

/** A transfer no longer needs its source: done, cancelled, or gone from the list. A failed one
 *  can be tried again, so its copy stays (until the app's next start). */
export function transferReleases(t: Pick<Transfer, "state"> | undefined): boolean {
  return !t || t.state === "done" || t.state === "cancelled";
}

/** The copy `path` goes once the upload `id` is over (see {@link transferReleases}). */
export function releaseAfterTransfer(
  id: string,
  path: string,
  list: () => Promise<Transfer[]> = () => listTransfers(),
  deps: Deps = defaultDeps,
): void {
  if (!isPhoneCopy(path)) return;
  transferHolds.set(id, path);
  if (transferTimer) return;
  const tick = async () => {
    transferTimer = null;
    try {
      const items = await list();
      const byId = new Map(items.map((t) => [t.id, t]));
      for (const [tid, p] of [...transferHolds]) {
        if (!transferReleases(byId.get(tid))) continue;
        transferHolds.delete(tid);
        // Another upload of the same copy may still read it.
        if (![...transferHolds.values()].includes(p)) releaseCopy(p, deps);
      }
    } catch {
      // The engine did not answer: ask again next time.
    }
    if (transferHolds.size > 0) transferTimer = setTimeout(() => void tick(), TRANSFER_POLL_MS);
  };
  transferTimer = setTimeout(() => void tick(), TRANSFER_POLL_MS);
}

// ------------------------------------------------------------------ installs

/** The copies the install list still needs: every one of a package not installed yet (a failed
 *  one can be tried again). Removing it from the list, or its install finishing, lets it go. */
export function installCopiesNeeded(
  items: readonly Pick<InstallItem, "path" | "state">[],
  isCopy: (path: string) => boolean = isPhoneCopy,
): Set<string> {
  return new Set(items.filter((i) => i.state !== "done" && isCopy(i.path)).map((i) => i.path));
}

/** Follow the install list (`subscribe` to its store) and remove each copy once no package on it
 *  needs it. Returns the stop function. */
export function watchInstallCopies(
  subscribe: (cb: (s: { items: InstallItem[] }) => void) => () => void,
  deps: Deps = defaultDeps,
): () => void {
  let held = new Set<string>();
  return subscribe((s) => {
    const now = installCopiesNeeded(s.items);
    for (const p of held) if (!now.has(p)) releaseCopy(p, deps);
    held = now;
  });
}

/** For tests: forget every copy and hold. */
export function resetPickedForTests(): void {
  copies.clear();
  transferHolds.clear();
  if (transferTimer) clearTimeout(transferTimer);
  transferTimer = null;
  stopAsked = false;
  usePickedFiles.setState({ preparing: null, problem: null });
}
