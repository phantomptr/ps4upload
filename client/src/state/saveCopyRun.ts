// Backup & Restore › Match another PS4: the saves being copied across. Kept outside the screen, so
// opening another page (or console) doesn't end it after the save it is at.
import { create } from "zustand";
import { copyMissingSave, type MatchSave } from "../api/consoleMatch";
import { listTransfers, type Transfer } from "../api/engine";
import { saveKey } from "../lib/consoleMatch";
import { errorText, explainReason } from "../lib/errorText";
import { errorWords, followTransfers, useActivity } from "./activity";
import { tr } from "./lang";

/** One save to copy, with its game's name. */
export interface SaveToCopy {
  save: MatchSave;
  name: string;
}

export interface SaveCopyRun {
  /** Onto a USB drive on the other PS4, for a game never saved there. */
  usb: boolean;
  done: number;
  total: number;
  /** `saveKey` of each save copied by this run. */
  copied: string[];
  failed: { key: string; name: string; why: string }[];
  stopping: boolean;
  over: boolean;
}

/** By `saveCopyKey`: one run for each pair of PS4s. */
export const useSaveCopyRuns = create<{ byPair: Record<string, SaveCopyRun> }>(() => ({ byPair: {} }));

export const saveCopyKey = (from: string, to: string) => `${from}>${to}`;

const put = (key: string, p: Partial<SaveCopyRun>) =>
  useSaveCopyRuns.setState((s) => ({ byPair: { ...s.byPair, [key]: { ...s.byPair[key], ...p } } }));

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Waits until these uploads ended; the first that did badly, or null. One that is no longer listed
 *  (the engine was started again, and does not keep them) is no copy: "unknown". */
async function ended(ids: string[]): Promise<Transfer | "unknown" | null> {
  let misses = 0;
  for (;;) {
    try {
      const mine = (await listTransfers({ quiet: true })).filter((t) => ids.includes(t.id));
      misses = 0;
      const bad = mine.find((t) => t.state === "failed" || t.state === "cancelled");
      if (bad) return bad;
      if (mine.every((t) => t.state === "done")) return ids.length > 0 && ids.every((id) => mine.some((t) => t.id === id)) ? null : "unknown";
    } catch (e) {
      if (++misses > 30) throw e;
    }
    await sleep(1000);
  }
}

/** Copies `saves` one after another. Does nothing while a run between the two is going. */
export async function copySaves(from: string, to: string, saves: readonly SaveToCopy[], drive?: string): Promise<void> {
  const key = saveCopyKey(from, to);
  const run = () => useSaveCopyRuns.getState().byPair[key];
  if (run() && !run().over) return;
  put(key, { usb: !!drive, done: 0, total: saves.length, copied: [], failed: [], stopping: false, over: false });
  for (const { save, name } of saves) {
    if (run().stopping) break;
    const { start, finish } = useActivity.getState();
    const act = start("save_restore", name, { addr: to, detail: from });
    let why: string | null = null;
    try {
      const ids = await copyMissingSave(from, to, save, drive, { quiet: true });
      followTransfers(act, ids);
      const bad = await ended(ids);
      if (bad === "unknown") why = tr("activity_lost_engine");
      else if (bad) {
        const p = explainReason(bad.reason ?? bad.state, bad.error ?? "");
        why = tr(p.key, p.params);
      }
    } catch (e) {
      why = errorText(tr, e);
      finish(act, "failed", { error: errorWords(e) });
    }
    if (why === null) put(key, { copied: [...run().copied, saveKey(save)] });
    else put(key, { failed: [...run().failed, { key: saveKey(save), name, why }] });
    put(key, { done: run().done + 1 });
  }
  put(key, { over: true });
}

/** Stops after the save being copied. */
export function stopSaveCopy(from: string, to: string): void {
  const key = saveCopyKey(from, to);
  if (useSaveCopyRuns.getState().byPair[key]) put(key, { stopping: true });
}

/** Forgets how the last run went; one still going stays. */
export function clearSaveCopy(from: string, to: string): void {
  const key = saveCopyKey(from, to);
  if (!useSaveCopyRuns.getState().byPair[key]?.over) return;
  useSaveCopyRuns.setState((s) => ({ byPair: Object.fromEntries(Object.entries(s.byPair).filter(([k]) => k !== key)) }));
}
