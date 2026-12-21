/**
 * Puts a PS4 in rest mode once its uploads and installs have all finished, when its Settings ›
 * This PS4 asks for it (off by default: a console going to sleep by itself would be a surprise). Waits
 * REST_DELAY_MS first and looks again, so the next queued job keeps it awake. Uses the engine's
 * power route; the result shows in the app as a message.
 */
import { listTransfers, powerControl } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { REST_DELAY_MS, restTrigger, stillBusy, transferring } from "../lib/restAfterJobs";
import { onActivityFinished, useActivity } from "./activity";
import { consoleSettings } from "./consoleSettings";
import { useConsolesStore } from "./consoles";
import { useInstallQueue } from "./installQueue";
import { tr } from "./lang";
import { pushNotice } from "./toasts";

const timers = new Map<string, ReturnType<typeof setTimeout>>();

const busyNow = (addr: string) => stillBusy(addr, useActivity.getState().entries, useInstallQueue.getState().queue);

async function check(addr: string) {
  timers.delete(addr);
  if (!consoleSettings(addr).restAfterJobs || busyNow(addr)) return;
  // The engine's own list: another browser's upload, or a retried one, is only there. While one
  // runs (or the engine can't say), looked at again later.
  const clear = await listTransfers({ quiet: true }).then(
    (all) => !transferring(addr, all),
    () => false,
  );
  if (timers.has(addr)) return;
  if (!clear) return later(addr);
  if (!consoleSettings(addr).restAfterJobs || busyNow(addr)) return;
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
  later(addr);
});
