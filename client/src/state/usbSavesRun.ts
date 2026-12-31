/**
 * Saves › USB drive, "all" at once: every game's saves onto the drive, or every set on it put back.
 * The engine answers when the uploads have been queued, not when they are done, and a drive pulled
 * out then has part of the saves: so a save counts once its uploads ended well. Kept outside the
 * screen, so another page can be opened meanwhile.
 */
import { create } from "zustand";
import { listTransfers } from "../api/engine";
import { transfersOutcome } from "../lib/activity";
import { errorText, explainReason } from "../lib/errorText";
import { errorWords, followTransfers, useActivity } from "./activity";
import { tr } from "./lang";

export interface UsbSavesRun {
  op: "backup" | "restore";
  total: number;
  /** Whose uploads all ended well. */
  done: number;
  failed: number;
  /** Users left out: they have no account ID. */
  skipped: number;
  /** Why the first one failed. */
  why: string;
  over: boolean;
}

/** One game's saves: `go` starts them and answers the uploads to wait for. */
export interface UsbSavesItem {
  label: string;
  detail: string;
  go: () => Promise<{ transfers: string[]; skipped?: number }>;
}

export const useUsbSavesRuns = create<{ byAddr: Record<string, UsbSavesRun> }>(() => ({ byAddr: {} }));

const POLL_MS = 1000;
/** Looks at the uploads that fail in a row before how they ended counts as not known. */
const MAX_MISSES = 120;

const put = (addr: string, p: Partial<UsbSavesRun>) =>
  useUsbSavesRuns.setState((s) => ({ byAddr: { ...s.byAddr, [addr]: { ...s.byAddr[addr], ...p } } }));

/** Runs all of them. Does nothing while a run on this PS4 is going. */
export async function runUsbSaves(addr: string, op: UsbSavesRun["op"], items: readonly UsbSavesItem[]): Promise<void> {
  const run = () => useUsbSavesRuns.getState().byAddr[addr];
  if (run() && !run().over) return;
  put(addr, { op, total: items.length, done: 0, failed: 0, skipped: 0, why: "", over: false });
  const fail = (why: string) => put(addr, { failed: run().failed + 1, why: run().why || why });

  let waiting: string[][] = [];
  for (const item of items) {
    const { start, finish } = useActivity.getState();
    const act = start(op === "backup" ? "upload" : "save_restore", item.label, { addr, detail: item.detail });
    try {
      const r = await item.go();
      if (r.skipped) put(addr, { skipped: run().skipped + r.skipped });
      if (r.transfers.length === 0) {
        // Nothing was sent: every user of this game was left out.
        const why = r.skipped ? tr("saves_usb_skipped", { count: r.skipped }) : tr("err_request_failed");
        finish(act, "failed", { error: why });
        fail(r.skipped ? "" : why);
        continue;
      }
      followTransfers(act, r.transfers);
      waiting.push(r.transfers);
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      fail(errorText(tr, e));
    }
  }

  let misses = 0;
  while (waiting.length > 0) {
    try {
      const list = await listTransfers({ quiet: true });
      misses = 0;
      waiting = waiting.filter((ids) => {
        const r = transfersOutcome(ids, list);
        if (r.outcome === "running") return true;
        if (r.outcome === "done") put(addr, { done: run().done + 1 });
        else {
          const bad = list.find((t) => ids.includes(t.id) && (t.state === "failed" || t.state === "cancelled"));
          const p = bad && explainReason(bad.reason ?? bad.state, bad.error ?? "");
          // No longer listed: the engine started again meanwhile.
          fail(p ? tr(p.key, p.params) : tr("activity_lost_engine"));
        }
        return false;
      });
    } catch {
      if (++misses >= MAX_MISSES) {
        for (let n = waiting.length; n > 0; n--) fail(tr("activity_lost_engine"));
        waiting = [];
      }
    }
    if (waiting.length > 0) await new Promise((r) => setTimeout(r, POLL_MS));
  }
  put(addr, { over: true });
}

/** Forgets how the last run went; one still going stays. */
export function clearUsbSaves(addr: string): void {
  if (!useUsbSavesRuns.getState().byAddr[addr]?.over) return;
  useUsbSavesRuns.setState((s) => ({ byAddr: Object.fromEntries(Object.entries(s.byAddr).filter(([k]) => k !== addr)) }));
}
