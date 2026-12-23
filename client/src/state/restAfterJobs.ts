/**
 * Puts a PS4 in rest mode once its uploads and installs have all finished, when its Settings ›
 * This PS4 asks for it (off by default: a console going to sleep by itself would be a surprise). Waits
 * REST_DELAY_MS first and looks again, so the next queued job keeps it awake; so does someone who
 * plays on it, and for a while after ({@link LOOKS_AFTER_PLAY}). Uses the engine's power route; the result shows in the app as a message.
 */
import { getRunningApp, listTransfers, powerControl, request } from "../api/engine";
import { rpStatus } from "../api/remotePlay";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { MAX_UNKNOWN, REST_DELAY_MS, restTrigger, stillBusy, transferring } from "../lib/restAfterJobs";
import { onActivityFinished, useActivity } from "./activity";
import { consoleSettings } from "./consoleSettings";
import { useConsolesStore } from "./consoles";
import { useInstallQueue } from "./installQueue";
import { tr } from "./lang";
import { pushNotice } from "./toasts";

const timers = new Map<string, ReturnType<typeof setTimeout>>();

const busyNow = (addr: string) => stillBusy(addr, useActivity.getState().entries, useInstallQueue.getState().queue);

/** Looks in a row that must find nothing once someone was seen playing (5 minutes): between two games
 *  nothing runs either. */
export const LOOKS_AFTER_PLAY = 10;

/** What the PS4 is in use for now: a transfer (the engine's own list has another browser's upload,
 *  or a retried one), or someone who plays (Remote Play, a Play Room, a game). Null when one of them
 *  can't be told. */
async function inUse(addr: string): Promise<"transfer" | "play" | "no" | null> {
  const quiet = { quiet: true };
  try {
    const [transfers, stream, room, app] = await Promise.all([
      listTransfers(quiet),
      rpStatus(addr, quiet),
      request<{ open?: unknown }>(`/api/join?addr=${encodeURIComponent(addr)}`, quiet),
      getRunningApp(addr, quiet),
    ]);
    if (stream.session !== "idle" || room.open === true || app.running) return "play";
    return transferring(addr, transfers) ? "transfer" : "no";
  } catch {
    return null;
  }
}

/** Looks in a row that could not tell, per PS4. */
const unknown = new Map<string, number>();
/** Looks that must still find nothing, per PS4 someone played on. */
const quietLeft = new Map<string, number>();

async function check(addr: string) {
  timers.delete(addr);
  if (!consoleSettings(addr).restAfterJobs) return;
  // A download, a copy or a delete goes on: nothing else looks again when it ends.
  if (busyNow(addr)) return later(addr);
  const used = await inUse(addr);
  if (timers.has(addr)) return;
  if (used === null) {
    // It may be off: one that comes back much later must not be put to rest for a job long over.
    const looks = (unknown.get(addr) ?? 0) + 1;
    unknown.set(addr, looks);
    if (looks < MAX_UNKNOWN) later(addr);
    return;
  }
  unknown.delete(addr);
  if (used === "play") quietLeft.set(addr, LOOKS_AFTER_PLAY);
  if (used !== "no") return later(addr);
  const left = (quietLeft.get(addr) ?? 1) - 1;
  if (left > 0) {
    quietLeft.set(addr, left);
    return later(addr);
  }
  quietLeft.delete(addr);
  if (!consoleSettings(addr).restAfterJobs) return;
  if (busyNow(addr)) return later(addr);
  logAction("rest mode after the jobs finished");
  powerControl(addr, "rest").then(
    () => pushNotice("success", tr("rest_after_done")),
    (e: unknown) => pushNotice("warn", tr("rest_after_failed", { error: errorText(tr, e) })),
  );
}

function later(addr: string) {
  const old = timers.get(addr);
  if (old) clearTimeout(old);
  timers.set(addr, setTimeout(() => void check(addr), REST_DELAY_MS));
}

onActivityFinished((entry) => {
  const addr = restTrigger(entry, useConsolesStore.getState().selected);
  if (!addr || !consoleSettings(addr).restAfterJobs) return;
  unknown.delete(addr);
  later(addr);
});
