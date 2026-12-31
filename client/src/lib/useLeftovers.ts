/**
 * The look for leftovers in a PS4's data folder, what is picked of it, and its deletion: the same
 * for the Clean Up screen and for a game's page, which shows only that game's.
 */
import { useEffect, useState } from "react";
import {
  cancelCleanupScan,
  cleanupScanStatus,
  deleteLeftovers,
  pathGone,
  startCleanupScan,
  waitForJob,
  type CleanupItem,
  type CleanupScan,
} from "../api/engine";
import { useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { logAction } from "./appLog";
import { leafName, withoutPaths } from "./cleanup";
import { errorText, failedWith, needsConnection } from "./errorText";

const POLL_MS = 800;

/** How many leftovers one request deletes. */
const DELETE_AT_ONCE = 20;

export interface Removal {
  done: number;
  total: number;
  finished: boolean;
  /** Freed so far. */
  bytes: number;
  error?: string;
}

export function useLeftovers(addr: string) {
  const tr = useTr();
  const [scan, setScan] = useState<CleanupScan | null>(null);
  const [items, setItems] = useState<CleanupItem[]>([]);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [error, setError] = useState<{ error: unknown; connection: boolean } | null>(null);
  const [starting, setStarting] = useState(false);
  const [removal, setRemoval] = useState<Removal | null>(null);

  // Follow a running scan until it ends.
  useEffect(() => {
    if (!scan || scan.state !== "running") return;
    let live = true;
    const timer = setTimeout(() => {
      cleanupScanStatus(scan.id, { quiet: true })
        .then((s) => {
          if (!live) return;
          setScan(s);
          if (s.items) setItems(s.items);
        })
        .catch((e: unknown) => {
          if (!live) return;
          setScan((s) => (s ? { ...s, state: "failed" } : s));
          setError({ error: e, connection: needsConnection(e) });
        });
    }, POLL_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [scan]);

  const look = async () => {
    setStarting(true);
    setError(null);
    setItems([]);
    setPicked(new Set());
    setRemoval(null);
    logAction("cleanup: scan");
    try {
      const s = await startCleanupScan(addr);
      setScan(s);
      if (s.items) setItems(s.items);
    } catch (e) {
      setError({ error: e, connection: needsConnection(e) });
    } finally {
      setStarting(false);
    }
  };

  const stop = async () => {
    if (!scan) return;
    try {
      const s = await cancelCleanupScan(scan.id);
      setScan(s);
      if (s.items) setItems(s.items);
    } catch (e) {
      setError({ error: e, connection: needsConnection(e) });
    }
  };

  const toggle = (path: string) =>
    setPicked((s) => {
      const next = new Set(s);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  const toggleGroup = (of: CleanupItem[], on: boolean) =>
    setPicked((s) => {
      const next = new Set(s);
      for (const i of of) {
        if (on) next.add(i.path);
        else next.delete(i.path);
      }
      return next;
    });

  /** Deletes `chosen`, which the person said yes to. */
  const remove = async (chosen: CleanupItem[]) => {
    if (!chosen.length) return;
    const size = new Map(chosen.map((i) => [i.path, i.size]));
    logAction(`cleanup: delete ${chosen.length}`);
    const { start, finish } = useActivity.getState();
    const act = start("delete", tr("cleanup_activity_label", { n: chosen.length }), {
      addr,
      detail: "/data",
      totalBytes: chosen.reduce((n, i) => n + i.size, 0),
    });
    setRemoval({ done: 0, total: chosen.length, finished: false, bytes: 0 });
    const deleted: string[] = [];
    let freed = 0;
    let failure: string | undefined;
    /** What the PS4 could not delete, each in its words. */
    const failed: string[] = [];
    try {
      // A few at a time: the PS4 keeps only so many jobs, and the engine looks again before each
      // whether something needs the file.
      let left = chosen.map((i) => i.path);
      let notAllowed = 0;
      let inUse = 0;
      while (left.length) {
        const now = left.slice(0, DELETE_AT_ONCE);
        const r = await deleteLeftovers(addr, now);
        const later = r.refused.filter((x) => x.reason === "later").map((x) => x.path);
        // The PS4 took none of them: its other work fills it.
        if (later.length === now.length) {
          failure = tr("err_busy");
          break;
        }
        left = [...later, ...left.slice(DELETE_AT_ONCE)];
        const refused = r.refused.filter((x) => x.reason !== "later");
        notAllowed += refused.filter((x) => x.reason === "not_allowed").length;
        inUse += refused.filter((x) => x.reason !== "not_allowed").length;
        if (inUse) failure = tr("cleanup_refused_used", { n: inUse });
        if (notAllowed) failure = tr("cleanup_refused", { n: notAllowed });
        for (const j of r.jobs) {
          const job = await waitForJob(addr, j.job);
          const over = job === "gone" ? await pathGone(addr, j.path) : job.state === "done";
          if (!over) {
            const why = job === "gone" ? tr("err_job_unknown") : job.error;
            // The others were asked for already and go on there: they are followed all the same.
            failed.push(failedWith(tr, "cleanup_delete_failed_name", why, { name: leafName(j.path) }));
            continue;
          }
          deleted.push(j.path);
          freed += size.get(j.path) ?? 0;
          const progress = { done: deleted.length, bytes: freed };
          setRemoval((x) => (x ? { ...x, ...progress } : x));
        }
      }
    } catch (e) {
      failure = errorText(tr, e);
    }
    if (failed.length) failure = [...failed, ...(failure ? [failure] : [])].join("\n");
    finish(act, failure ? "failed" : "done", failure ? { error: failure, bytes: freed } : { bytes: freed });
    const gone = new Set(deleted);
    setItems((list) => withoutPaths(list, gone));
    setPicked((s) => new Set([...s].filter((p) => !gone.has(p))));
    setRemoval((x) => (x ? { ...x, finished: true, error: failure } : x));
  };

  return {
    scan,
    items,
    picked,
    error,
    starting,
    removal,
    running: scan?.state === "running",
    removing: !!removal && !removal.finished,
    look,
    stop,
    toggle,
    toggleGroup,
    remove,
    dismissRemoval: () => setRemoval(null),
  };
}

export type Leftovers = ReturnType<typeof useLeftovers>;
