/**
 * Runs the Workshop's queue (lib/workshopQueue): one build at a time on the engine, the next one
 * started when it ends. The queue is kept on this device; the engine's builds go on without the
 * app, but the next one starts only while the app is open.
 */
import { create } from "zustand";
import { EngineError, cancelPackageBuild, listPackageBuilds, packageBuildStatus, startPackageBuild } from "../api/engine";
import { logAction } from "../lib/appLog";
import { engineWords, errorText } from "../lib/errorText";
import { PACKAGE_REASON_KEYS } from "../lib/packageBuild";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { isQueued, moved, parseQueue, withoutFinished, type QueueChoices, type QueueGame } from "../lib/workshopQueue";
import { useInstallQueue } from "./installQueue";
import { tr } from "./lang";
import { isBuildFollowed, trackBuild, usePackageBuilds } from "./packageBuilds";

const KEY = "ps4upload.workshop.queue.v1";
/** The Workshop's work folder, as set when each game's turn comes (screens/Workshop). */
const WORK_KEY = "ps4upload.package.work_dir";
const POLL_MS = 1000;
/** Failed checks in a row before a build counts as lost. */
const MAX_FAILURES = 180;

interface WorkshopQueue {
  items: QueueGame[];
  /** The queue goes on to the next game. */
  running: boolean;
  /** It was running when the app closed: the rest wait for Start. */
  stoppedByClose: boolean;
  /** False: it is in the queue already. */
  add: (game: Pick<QueueGame, "source" | "update" | "wholeGame"> & QueueChoices) => boolean;
  update: (id: string, change: Partial<QueueChoices>) => void;
  remove: (id: string) => void;
  retry: (id: string) => void;
  move: (id: string, delta: -1 | 1) => void;
  clearFinished: () => void;
  start: () => void;
  /** After the game being made. */
  stop: () => void;
  /** Stops the game being made. */
  cancel: (id: string) => void;
}

const kept = parseQueue(safeGetItem(KEY));

export const useWorkshopQueue = create<WorkshopQueue>((set, get) => {
  const put = (items: QueueGame[]) => {
    safeSetItem(KEY, JSON.stringify(items));
    set({ items });
  };
  const change = (id: string, next: Partial<QueueGame>) => put(get().items.map((i) => (i.id === id ? { ...i, ...next } : i)));
  const sleep = () => new Promise((r) => setTimeout(r, POLL_MS));

  /** Follows a build to its end. */
  const follow = async (id: string, buildId: string): Promise<void> => {
    let failures = 0;
    for (;;) {
      if (!get().items.some((i) => i.id === id)) return;
      try {
        const b = await packageBuildStatus(buildId, { quiet: true });
        failures = 0;
        usePackageBuilds.getState().put(b);
        if (b.state !== "running") {
          change(id, { status: b.state, output: b.output, ...(b.error ? { error: engineWords(tr, undefined, b.error) } : {}) });
          const item = get().items.find((i) => i.id === id);
          if (b.state === "done" && b.make === "pkg" && item?.installOn) useInstallQueue.getState().add(item.installOn, "computer", [b.output]);
          return;
        }
      } catch (e) {
        const gone = e instanceof EngineError && e.reason === "not_found";
        if (gone || ++failures >= MAX_FAILURES) {
          change(id, { status: "failed", error: tr("activity_lost_engine") });
          return;
        }
      }
      await sleep();
    }
  };

  /** Makes one game: false when the engine is busy with another. */
  const make = async (item: QueueGame): Promise<boolean> => {
    try {
      const b = await startPackageBuild({
        source: item.source,
        update: item.update,
        wholeGame: item.wholeGame,
        outputDir: item.outputDir || undefined,
        workDir: safeGetItem(WORK_KEY)?.trim() || undefined,
        keepBoth: true,
        gentle: item.gentle,
        make: item.make,
      });
      logAction(`workshop: making ${item.source}`);
      change(item.id, { status: "running", buildId: b.id, error: undefined });
      trackBuild(b);
      await follow(item.id, b.id);
      return true;
    } catch (e) {
      if (e instanceof EngineError && e.reason === "busy") return false;
      const key = e instanceof EngineError && e.reason ? PACKAGE_REASON_KEYS[e.reason] : undefined;
      change(item.id, { status: "failed", error: key ? tr(key) : errorText(tr, e) });
      return true;
    }
  };

  let looping = false;
  const loop = async () => {
    if (looping) return;
    looping = true;
    try {
      while (get().running) {
        const next = get().items.find((i) => i.status === "pending");
        if (!next) break;
        // Another build runs (started in ④, or by an assistant): its turn comes after.
        if (!(await make(next))) await sleep();
      }
    } finally {
      looping = false;
      set({ running: false });
    }
  };

  return {
    items: kept,
    running: false,
    stoppedByClose: kept.some((i) => i.status === "running") && kept.some((i) => i.status === "pending"),
    add: (game) => {
      if (isQueued(get().items, game.source, game.update)) return false;
      put([...get().items, { ...game, id: `w${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}`, status: "pending" }]);
      return true;
    },
    update: (id, next) => put(get().items.map((i) => (i.id === id && i.status === "pending" ? { ...i, ...next } : i))),
    remove: (id) => put(get().items.filter((i) => i.id !== id || i.status === "running")),
    retry: (id) => change(id, { status: "pending", error: undefined, buildId: undefined, output: undefined }),
    move: (id, delta) => put(moved(get().items, id, delta)),
    clearFinished: () => put(withoutFinished(get().items)),
    start: () => {
      set({ running: true, stoppedByClose: false });
      void loop();
    },
    stop: () => set({ running: false }),
    cancel: (id) => {
      const b = get().items.find((i) => i.id === id)?.buildId;
      if (b) void cancelPackageBuild(b).catch(() => undefined);
    },
  };
});

let resumed = false;

/** A game that was being made when the app closed is followed to its end (once, when the Workshop
 *  opens). */
export async function resumeWorkshopQueue(): Promise<void> {
  if (resumed) return;
  resumed = true;
  const item = useWorkshopQueue.getState().items.find((i) => i.status === "running" && i.buildId);
  if (!item?.buildId) return;
  for (;;) {
    let b;
    try {
      b = (await listPackageBuilds({ quiet: true })).find((x) => x.id === item.buildId);
    } catch {
      // The engine is not up yet: asked again the next time.
      resumed = false;
      return;
    }
    const state = b?.state ?? "failed";
    if (state !== "running") {
      const error = b ? b.error : tr("activity_lost_engine");
      const items = useWorkshopQueue
        .getState()
        .items.map((i) => (i.id === item.id ? { ...i, status: state as QueueGame["status"], output: b?.output, ...(error ? { error } : {}) } : i));
      safeSetItem(KEY, JSON.stringify(items));
      useWorkshopQueue.setState({ items });
      if (b?.state === "done" && b.make === "pkg" && item.installOn) useInstallQueue.getState().add(item.installOn, "computer", [b.output]);
      return;
    }
    if (b && !isBuildFollowed(b.id)) usePackageBuilds.getState().put(b);
    await new Promise((r) => setTimeout(r, POLL_MS));
  }
}
