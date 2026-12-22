/**
 * Every send of the helper goes through here: what it would do to a helper already running there
 * is checked first (lib/helperGuard), and asked in the app's own dialog
 * (components/HelperSendDialogs). A helper is sent only when the person pressed for it.
 */
import { create } from "zustand";
import { EngineError, getConsoleStatus, getEngineVersion, sendHelper } from "../api/engine";
import { meshAnnounce } from "../api/mesh";
import type { AlertOptions, ConfirmOptions } from "../components/ConfirmDialog";
import { logAction } from "../lib/appLog";
import { helperSendError } from "../lib/errorText";
import { busyText, replaceCheck, workText } from "../lib/helperGuard";
import { showLoaderHelp } from "../lib/loaderStart";
import { usePayloadsStore } from "../lib/payloads";
import { track } from "./activity";
import { recheckSoon } from "./consoleStatus";
import { tr } from "./lang";
import { meshFor, refreshMesh } from "./mesh";
import { usePairing } from "./pairing";

interface Asker {
  confirm: (o: ConfirmOptions) => Promise<boolean>;
  alert: (o: AlertOptions) => Promise<void>;
}
let asker: Asker | null = null;

/** The shell's dialogs; returns what takes them away again. */
export function setHelperSendAsker(a: Asker): () => void {
  asker = a;
  return () => {
    if (asker === a) asker = null;
  };
}

export interface SendOptions {
  /** The ELF loader's port; the one typed for this PS4, if any, when left out. */
  port?: number;
  /** Where it was pressed, for the app's log. */
  how: string;
  /** The person was already told it restarts the helper for the device using it. */
  explained?: boolean;
  /** The screen shows LoaderClosedCard itself when nothing answers on the ELF loader's port. */
  showsLoaderHelp?: boolean;
}

/** The PS4 whose ELF loader did not answer a send: the shell then shows how to start it
 *  (components/HelperSendDialogs), whichever button was pressed. */
export const useLoaderHelp = create<{ ps4: { addr: string; name?: string } | null; close: () => void }>((set) => ({
  ps4: null,
  close: () => set({ ps4: null }),
}));

/** How long a send waits to hear what other devices do on the PS4. */
const MESH_WAIT_MS = 4000;

/** Whether the helper may be sent to `addr` now, asking what needs asking: "confirmed" when the
 *  person agreed to something the engine would otherwise refuse. */
async function mayReplace(addr: string, explained: boolean): Promise<"no" | "yes" | "confirmed"> {
  let agreed = explained;
  const [status, engine] = await Promise.all([
    getConsoleStatus(addr, { quiet: true, timeoutMs: 5000 }).catch(() => null),
    getEngineVersion({ quiet: true }).catch(() => null),
  ]);
  if (status?.helperUp && status.paired === false && !explained) {
    // It runs; this device is only not let in yet. That comes first, not a send.
    void usePairing.getState().openFor(addr);
    return "no";
  }
  if (status?.helperUp && status.paired !== false) {
    // Who else is busy there, as of now; a helper too slow to say holds nothing up.
    await Promise.race([refreshMesh(addr), new Promise((r) => setTimeout(r, MESH_WAIT_MS))]);
  }
  const mesh = meshFor(addr);
  // The engine sends the helper it carries, which is its own version.
  const check = replaceCheck(status, mesh.error ? null : mesh.state, engine?.version || null);
  if (!check) return agreed ? "confirmed" : "yes";
  if (check.same) {
    await asker?.alert({ title: tr("helper_already_title"), body: tr("helper_already_body", { version: check.same }) });
    return "no";
  }
  if (check.downgrade) {
    const ok = await asker?.confirm({
      title: tr("mesh_downgrade_title", check.downgrade),
      body: tr("mesh_downgrade_body"),
      confirmLabel: tr("mesh_downgrade_confirm"),
      danger: true,
    });
    if (!ok) return "no";
    agreed = true;
  }
  if (check.busy.length > 0) {
    const ok = await asker?.confirm({
      title: tr("mesh_busy_title"),
      body: tr("mesh_busy_body", { work: busyText(tr, check.busy) }),
      confirmLabel: tr("mesh_busy_confirm"),
      danger: true,
    });
    if (!ok) return "no";
    agreed = true;
  } else if (check.work) {
    const ok = await asker?.confirm({
      title: tr("helper_replace_console_busy_title"),
      body: tr("helper_replace_console_busy_body", { work: workText(tr, check.work) }),
      confirmLabel: tr("mesh_busy_confirm"),
      danger: true,
    });
    if (!ok) return "no";
    agreed = true;
  }
  if (mesh.supported) {
    // Best effort: the other devices hear why the helper goes away for a moment.
    const text = engine?.version ? `sending helper v${engine.version}` : "sending the helper";
    await meshAnnounce(addr, "restart", text, { timeoutMs: 3000 }).catch(() => undefined);
  }
  return agreed ? "confirmed" : "yes";
}

/** Sends the helper to a PS4, as an Activity entry. False when it was not sent: the same one
 *  already runs, this device has to be let in first, or the person said no. Throws as
 *  `sendHelper` does. */
export async function sendHelperTo(addr: string, name: string | undefined, opts: SendOptions): Promise<boolean> {
  const may = await mayReplace(addr, opts.explained === true);
  if (may === "no") return false;
  const port = opts.port ?? usePayloadsStore.getState().helperPortFor(addr);
  const send = (confirmed: boolean) => track("helper", name || addr, { addr }, () => sendHelper(addr, undefined, port, confirmed));
  try {
    await send(may === "confirmed");
  } catch (e) {
    if (showLoaderHelp(e, port) && !opts.showsLoaderHelp) useLoaderHelp.setState({ ps4: { addr, name } });
    // The engine knows of something this app did not see just before (another device started, a
    // newer helper): the same question, then once more.
    const refused = e instanceof EngineError && e.status === 409 && (e.reason === "helper_newer" || e.reason === "console_busy");
    if (!refused || may === "confirmed" || !asker) throw e;
    const newer = e.reason === "helper_newer";
    const ok = await asker.confirm({
      title: tr(newer ? "notif_helper_newer_title" : "mesh_busy_title"),
      body: newer ? tr("mesh_downgrade_body") : helperSendError(tr, e),
      confirmLabel: tr(newer ? "mesh_downgrade_confirm" : "mesh_busy_confirm"),
      danger: true,
    });
    if (!ok) return false;
    await send(true);
  }
  logAction(`send helper (${opts.how})`);
  recheckSoon(addr);
  return true;
}
