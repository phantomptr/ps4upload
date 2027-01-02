/**
 * The install list every screen shares. The engine runs it (its queue: one package at a time per
 * PS4, in order, kept over a restart and the same for every app using the engine); this store
 * reads the queue every 2 s (every 15 s while nothing in it can run: lib/queue.ts), turns its install
 * items into rows (lib/install.ts), and follows
 * each install in Activity.
 */
import { create } from "zustand";
import {
  addToQueue,
  deletePath,
  waitForDelete,
  listGames,
  listQueue,
  removeQueueItem,
  resumeQueueItem,
  type QueueConsole,
  type QueueItem,
} from "../api/engine";
import { isCopy, readAutoRemove } from "../lib/onPs4Packages";
import { logAction } from "../lib/appLog";
import { watchInstallCopies } from "../lib/pickedFiles";
import { explainError, withDetails, type PlainError } from "../lib/errorText";
import { followTransfers, isFollowed, useActivity } from "./activity";
import { QUEUE_POLL_MS, queuePace, uploadsToFollow } from "../lib/queue";
import { tr } from "./lang";
import { pushNotice } from "./toasts";
import { namesIn } from "../lib/folderNames";
import { fromQueueItem, isPackageLink, packageName, type InstallItem, type InstallProblem, type InstallSource } from "../lib/install";

/** Where a package copied to the PS4 first goes. */
export const COPY_FOLDER = "/data/pkg";

interface InstallQueueStore {
  items: InstallItem[];
  /** Every item of the engine's queue (uploads too), for the queue card on Transfers. */
  queue: QueueItem[];
  /** How each PS4's line stands (running, or what it waits for). */
  queueConsoles: QueueConsole[];
  /** Goes up after a package finished and the games list was read again (Games reloads). */
  gamesChanged: number;
  /** Why the last change to the list failed (adding, removing); null once one works. */
  error: PlainError | null;
  /** Adds the packages at the end of the engine's queue for that PS4, in the order given. Those in
   *  `over` install over a game the PS4 already has. */
  add: (addr: string, source: InstallSource, paths: string[], over?: readonly string[]) => void;
  /** Copies each package to the PS4 and installs it from there, for a PS4 that can't download from
   *  this computer. The copy goes where no file of its name is. `instead`: the item it is for, taken
   *  off the list once the others are on it (never when they could not be added). */
  addByCopy: (addr: string, paths: string[], instead?: string) => void;
  remove: (id: string) => void;
  clearFinished: () => void;
  /** Uninstall the title, then install the package again (after the person confirmed). */
  reinstall: (id: string) => void;
  /** Install the package over the game the PS4 has, uninstalling nothing. */
  installOver: (id: string) => void;
  /** Read the queue now. */
  refresh: () => Promise<void>;
}

/** An install problem in words, for the history. */
function problemWords(p: InstallProblem): string {
  return [tr(p.key, p.params), p.also ? tr(p.also) : ""].filter(Boolean).join(" ");
}

async function change(job: () => Promise<unknown>, what: string): Promise<void> {
  try {
    await job();
    useInstallQueue.setState({ error: null });
  } catch (e) {
    logAction(`install: ${what} failed`);
    useInstallQueue.setState({ error: explainError(e) });
  }
  await pollFresh();
}

export const useInstallQueue = create<InstallQueueStore>((_set, get) => ({
  items: [],
  queue: [],
  queueConsoles: [],
  gamesChanged: 0,
  error: null,
  add: (addr, source, paths, over = []) => {
    if (paths.length === 0) return;
    logAction(`install: ${paths.length} package(s) added (${source})`);
    void change(async () => {
      for (const p of paths) {
        const req: Record<string, string> = source === "computer" ? { src: p } : { path: p };
        await addToQueue(addr, "install", over.includes(p) ? { ...req, over: true } : req);
      }
    }, "add");
  },
  addByCopy: (addr, paths, instead) => {
    if (paths.length === 0) return;
    logAction(`install: ${paths.length} package(s) added (copied to the PS4 first)`);
    void change(async () => {
      const there = new Set((await namesIn(addr, COPY_FOLDER)).keys());
      for (const src of paths) {
        const name = packageName(src);
        const dest = there.has(name) ? `${COPY_FOLDER}/${Date.now()}` : COPY_FOLDER;
        there.add(name);
        // In order, one at a time: the install starts once its copy is there.
        await addToQueue(addr, "upload", { src, dest });
        await addToQueue(addr, "install", { path: `${dest}/${name}` });
      }
      if (instead) await removeQueueItem(instead);
    }, "add by copy");
  },
  remove: (id) => {
    void change(() => removeQueueItem(id), "remove");
  },
  clearFinished: () => {
    const done = get().items.filter((i) => i.state === "done");
    void change(async () => {
      for (const i of done) await removeQueueItem(i.id);
    }, "clear");
  },
  reinstall: (id) => {
    logAction(`install: uninstall and install again (${id})`);
    void change(() => resumeQueueItem(id, "reinstall"), "reinstall");
  },
  installOver: (id) => {
    logAction(`install: install over the game (${id})`);
    void change(() => resumeQueueItem(id, "over"), "install over");
  },
  refresh: () => pollFresh(),
}));

// A package picked on a phone was copied into the app: the copy goes once it is installed or off
// the list.
watchInstallCopies((cb) => useInstallQueue.subscribe(cb));

/** Queue item → its running Activity entry. */
function activityOf(queueId: string): string | undefined {
  return useActivity.getState().entries.find((e) => e.queueItem === queueId && e.outcome === "running")?.id;
}

/** Each install that runs has an Activity entry, ended with it. */
function follow(before: InstallItem[], now: InstallItem[]): void {
  const activity = useActivity.getState();
  for (const item of now) {
    let act = activityOf(item.id);
    const working = item.state === "uninstalling" || item.state === "starting" || item.state === "installing";
    if (working && !act) {
      const kind =
        item.source === "computer" ? (isPackageLink(item.path) ? "install_link" : "install") : "install_file";
      act = activity.start(kind, item.name, {
        addr: item.addr,
        detail: item.path,
        totalBytes: item.size || undefined,
        queueItem: item.id,
      });
    }
    if (!act) continue;
    if (working) {
      if (item.length > 0) activity.update(act, { bytes: item.transferred, totalBytes: item.length });
      continue;
    }
    if (item.state === "done") activity.finish(act, "done", { totalBytes: item.size || item.length || undefined });
    else if (item.state === "failed" || item.state === "already")
      activity.finish(act, "failed", {
        error: item.state === "already" ? tr("install_state_already") : item.problem ? problemWords(item.problem) : undefined,
      });
    else activity.finish(act, "stopped");
  }
  // Gone from the queue while it ran (removed by another app): ended.
  for (const item of before) {
    if (now.some((i) => i.id === item.id)) continue;
    const act = activityOf(item.id);
    if (act) activity.finish(act, "stopped");
  }
  // Finished just now: the Games screen shows it without a manual refresh.
  for (const item of now) {
    const was = before.find((i) => i.id === item.id);
    if (item.state === "done" && was && was.state !== "done") {
      logAction(`install: ${item.name}: done`);
      // "Auto-delete each package from the PS4 after it installs": only a copy on its own storage.
      // (A package in parts stays: its parts are only read.)
      if (item.source === "console" && isCopy(item.path) && item.parts < 2 && readAutoRemove()) {
        logAction(`install: deleting the copy ${item.path}`);
        void deletePath(item.addr, item.path, { quiet: true })
          .then((job) => waitForDelete(item.addr, job, item.path))
          .catch((e) => {
            const name = item.path.split("/").pop() ?? item.path;
            pushNotice("critical", withDetails(tr, "captures_delete_failed_name", e, { name }));
          });
      }
      void listGames(item.addr, true)
        .then(() => useInstallQueue.setState((s) => ({ gamesChanged: s.gamesChanged + 1 })))
        .catch(() => {
          // The list is read again the next time Games opens.
        });
    }
  }
}

let polling: Promise<void> | null = null;
let started = false;
let next: ReturnType<typeof setTimeout> | undefined;
let pace = QUEUE_POLL_MS;

async function poll(): Promise<void> {
  if (polling) return polling;
  polling = (async () => {
    try {
      const list = await listQueue(undefined, { quiet: true });
      const items = list.items.filter((i) => i.kind === "install").map(fromQueueItem);
      const before = useInstallQueue.getState().items;
      useInstallQueue.setState({ items, queue: list.items, queueConsoles: list.consoles });
      pace = queuePace(list);
      follow(before, items);
      // The queue's uploads and archives end in Activity too, with the same message and system
      // notification as an upload started from this app.
      for (const u of uploadsToFollow(list.items, isFollowed)) {
        const dest = typeof u.request.dest === "string" ? u.request.dest : undefined;
        const act = useActivity
          .getState()
          .start(u.kind === "archive" ? "extract" : "upload", u.label, { addr: u.addr, detail: dest });
        followTransfers(act, [u.job as string]);
      }
    } catch {
      // The last list stays until the engine answers again.
    } finally {
      polling = null;
      // Also after a look somebody asked for (something was added): that one sets the pace.
      if (started) {
        clearTimeout(next);
        next = setTimeout(() => void poll(), pace);
      }
    }
  })();
  return polling;
}

/** Reads the queue as it is now: a look already under way may have read it before the change. */
async function pollFresh(): Promise<void> {
  if (polling) await polling;
  await poll();
}

/** Reads the queue again and again while the app runs (called once by the app shell). */
export function startInstallQueue(): void {
  if (started || typeof window === "undefined") return;
  started = true;
  // Somebody looks again: what another device added meanwhile shows at once.
  if (typeof document !== "undefined")
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") void poll();
    });
  void poll();
}
