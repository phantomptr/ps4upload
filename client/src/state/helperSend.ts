/**
 * Every send of the helper goes through here: what it would do to a helper already running there
 * is checked first (lib/helperGuard), and asked in the app's own dialog
 * (components/HelperSendDialogs). A helper is sent only when the person pressed for it.
 *
 * How each send goes is kept per PS4 ({@link useHelperSends}) until the helper answers, so every
 * place with a button for it says the same (components/HelperSendStatus), and none stays silent.
 *
 * Where the person said GoldHEN runs, a press that finds nothing on port 9021 goes on: the ELF
 * loader through GoldHEN's port 9090, then the helper (lib/loaderStart). When port 9021 is still
 * closed after that, the ELF loader goes once more in its other form (an ELF, or raw code: GoldHEN's
 * loader was made for that, and may start nothing else), and the form that opened the port goes
 * first from then on.
 */
import { create } from "zustand";
import {
  downloadPayload,
  EngineError,
  getConsoleStatus,
  getEngineVersion,
  listPayloadSources,
  ownElfLoader,
  sendHelper,
  sendPayloadFile,
  type ConsoleStatus,
} from "../api/engine";
import { meshAnnounce } from "../api/mesh";
import type { AlertOptions, ConfirmOptions } from "../components/ConfirmDialog";
import { logAction } from "../lib/appLog";
import { errorText, helperSendError } from "../lib/errorText";
import { busyText, replaceCheck, workText } from "../lib/helperGuard";
import { isLoaderClosed, showLoaderHelp, startElfLoader, type LoaderChoice, type LoaderStep } from "../lib/loaderStart";
import { ELF_LOADER_PORT, loaderForms, usePayloadsStore, type LoaderForm } from "../lib/payloads";
import { track, useActivity } from "./activity";
import { recheckSoon, useConsoleStatusStore } from "./consoleStatus";
import { silenceNoticeFor, useHelperSilenceStore } from "./helperSilence";
import { tr } from "./lang";
import { meshFor, refreshMesh } from "./mesh";
import { usePairing } from "./pairing";
import { loaderChoiceNow } from "./ps4Firmware";
import { pushNotice } from "./toasts";

/** Where a send is: asking what runs there, the ELF loader's steps, the helper itself, and then
 *  waiting for it to answer. */
export type HelperSendStep = "check" | `loader_${LoaderStep}` | "helper" | "start";

export type HelperSendView =
  | { kind: "busy"; step: HelperSendStep }
  /** It answers. */
  | { kind: "up" }
  /** One was sent moments ago: it can go again at `until` (ms). Nothing sends it then by itself. */
  | { kind: "held"; until: number }
  /** Nothing took it on `port`: no loader runs there. `why`: what starting one said. */
  | { kind: "closed"; port: number; why?: string }
  /** The PS4 itself does not answer. */
  | { kind: "away" }
  /** Sent, and it has not answered since. */
  | { kind: "silent" }
  | { kind: "failed"; text: string };

export const useHelperSends = create<{ byAddr: Record<string, HelperSendView | undefined> }>(() => ({ byAddr: {} }));

function show(addr: string, view: HelperSendView | undefined): void {
  useHelperSends.setState((s) => ({ byAddr: { ...s.byAddr, [addr]: view } }));
}
const viewOf = (addr: string) => useHelperSends.getState().byAddr[addr];

export function useHelperSend(addr: string): HelperSendView | undefined {
  return useHelperSends((s) => s.byAddr[addr]);
}

/** Takes away what the last send said; one that is under way stays. */
export function clearHelperSend(addr: string): void {
  if (viewOf(addr) && viewOf(addr)?.kind !== "busy") show(addr, undefined);
}

/** How long a helper that was sent gets to answer, and how often it is asked. */
export const ANSWER_MS = 60_000;
const ASK_MS = 3_000;
/** "It answers" goes away after this. */
const UP_NOTE_MS = 6_000;
/** The engine's wait after a helper send, for an answer that does not say how much is left. */
const COOLDOWN_S = 120;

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
  /** The screen shows components/HelperSendStatus itself: no dialog when nothing answers on the ELF
   *  loader's port. */
  showsLoaderHelp?: boolean;
  /** The ELF loader to start through GoldHEN first (pressed for in LoaderClosedCard). */
  startLoader?: LoaderChoice;
}

/** The PS4 whose ELF loader did not answer a send: the shell then shows how to start it
 *  (components/HelperSendDialogs), whichever button was pressed. */
export const useLoaderHelp = create<{ ps4: { addr: string; name?: string } | null; close: () => void }>((set) => ({
  ps4: null,
  close: () => set({ ps4: null }),
}));

/** How long a send waits to hear what other devices do on the PS4. */
const MESH_WAIT_MS = 4000;

/** What the look before a send saw. */
interface Seen {
  /** The PS4 itself did not answer. */
  away: boolean;
  before: ConsoleStatus | null;
  /** The version this app's engine sends. */
  ours: string | null;
}

/** Whether the helper that answers is the one from before the send, not the new one. */
function stillTheOld(now: ConsoleStatus, { before, ours }: Seen): boolean {
  return !!before?.helperUp && now.helperVersion === before.helperVersion && now.helperVersion !== ours && now.paired === before.paired;
}

/** Whether the helper may be sent to `addr` now, asking what needs asking: "confirmed" when the
 *  person agreed to something the engine would otherwise refuse. `ps4` names it in every question: they
 *  come seconds after the press, maybe with another PS4 on show or a second send under way. */
async function mayReplace(addr: string, ps4: string, explained: boolean, seen: Seen): Promise<"no" | "yes" | "confirmed"> {
  let agreed = explained;
  const [status, engine] = await Promise.all([
    getConsoleStatus(addr, { quiet: true, timeoutMs: 5000 }).catch((e: unknown) => {
      if (e instanceof EngineError && (e.reason === "unreachable" || e.kind === "timeout")) seen.away = true;
      return null;
    }),
    getEngineVersion({ quiet: true }).catch(() => null),
  ]);
  seen.before = status;
  seen.ours = engine?.version || null;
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
    await asker?.alert({ title: tr("helper_already_title"), body: `${ps4}\n${tr("helper_already_body", { version: check.same })}` });
    return "no";
  }
  if (check.downgrade) {
    const ok = await asker?.confirm({
      title: tr("mesh_downgrade_title", check.downgrade),
      body: tr("mesh_downgrade_body"),
      details: [ps4],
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
      details: [ps4],
      confirmLabel: tr("mesh_busy_confirm"),
      danger: true,
    });
    if (!ok) return "no";
    agreed = true;
  } else if (check.work) {
    const ok = await asker?.confirm({
      title: tr("helper_replace_console_busy_title"),
      body: tr("helper_replace_console_busy_body", { work: workText(tr, check.work) }),
      details: [ps4],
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

const FORM_WORDS: Record<LoaderForm, string> = { elf: "as an ELF", raw: "as raw code" };

/** One send of the helper, with the ELF loader started through GoldHEN before it (`first`), or when
 *  nothing took it on port 9021 and the person said GoldHEN runs there. `why` gets what to say when
 *  that did not work. `forms`: the forms of the ELF loader still to try, the next one first. */
async function deliver(
  addr: string,
  port: number,
  confirmed: boolean,
  first: LoaderChoice | undefined,
  away: boolean,
  why: (text: string) => void,
  forms: readonly LoaderForm[] = loaderForms(usePayloadsStore.getState().said[addr]?.form),
): Promise<void> {
  const [form = "elf", other] = forms;
  if (first) {
    try {
      await startElfLoader(
        addr,
        first,
        {
          sources: () => listPayloadSources(),
          download: (id, tag) => downloadPayload(id, tag),
          own: () => ownElfLoader(),
          send: (a, path, p, raw) => track("payload", "elfldr", { addr: a, detail: String(p) }, () => sendPayloadFile(a, path, p, { raw })),
          wait: (ms) => new Promise<void>((r) => setTimeout(r, ms)),
        },
        (step) => show(addr, { kind: "busy", step: `loader_${step}` }),
        form,
      );
    } catch (e) {
      if (isLoaderClosed(e) && !other) {
        // Port 9090 took the other form moments ago and is gone now: that form stopped it. After a
        // restart of the PS4 this one goes first, and by itself: the person started the loader
        // through GoldHEN here, and its port took a file.
        usePayloadsStore.getState().say(addr, { runs: "goldhen", form });
        why(tr("loader_closed_9090_gone"));
      } else {
        why(isLoaderClosed(e) ? tr("loader_closed_9090_closed") : errorText(tr, e));
      }
      throw e;
    }
  }
  show(addr, { kind: "busy", step: "helper" });
  try {
    await sendHelper(addr, undefined, port, confirmed);
  } catch (e) {
    if (!showLoaderHelp(e, port)) throw e;
    if (first && other) {
      logAction(`send helper: port 9021 is still closed after the ELF loader went ${FORM_WORDS[form]}, sending it ${FORM_WORDS[other]}`);
      return deliver(addr, port, confirmed, first, away, why, [other]);
    }
    if (first) why(tr("loader_closed_still"));
    if (first || away || usePayloadsStore.getState().said[addr]?.runs !== "goldhen") throw e;
    const choice = await loaderChoiceNow(addr);
    if (choice.kind === "none" || choice.kind === "ask") throw e;
    logAction("send helper: nothing on port 9021, starting the ELF loader through port 9090");
    return deliver(addr, port, confirmed, choice, away, why, forms);
  }
  // It worked through GoldHEN: from now on one press does both, with the form that opened the port.
  if (first) usePayloadsStore.getState().say(addr, { runs: "goldhen", form });
}

/** What a failed send leaves on show. */
function failure(e: unknown, port: number, away: boolean, first: boolean, why: string | undefined): HelperSendView {
  if (e instanceof EngineError && e.reason === "cooldown") {
    return { kind: "held", until: Date.now() + (e.retryAfterS || COOLDOWN_S) * 1000 };
  }
  // (`why` without "nothing took it": the ELF loader's download failed. Its card says so.)
  if (isLoaderClosed(e) || why) return away && !first ? { kind: "away" } : { kind: "closed", port, ...(why ? { why } : {}) };
  return { kind: "failed", text: helperSendError(tr, e) };
}

/** Until the shell's own look at this PS4 finds the new helper up, or `ms` are over: it looks often
 *  after a send, and what it knows is not to be waited for once more. */
function shellSees(addr: string, seen: Seen, ms: number): Promise<boolean> {
  return new Promise((resolve) => {
    const from = Date.now();
    const end = (up: boolean) => {
      clearTimeout(timer);
      stop();
      resolve(up);
    };
    const timer = setTimeout(() => end(false), ms);
    const stop = useConsoleStatusStore.subscribe((s) => {
      const now = s.byAddr[addr];
      if (now?.status?.helperUp && (now.at ?? 0) >= from && !stillTheOld(now.status, seen)) end(true);
    });
  });
}

/** Asks until the helper that was just sent answers, for about a minute. */
async function awaitAnswer(addr: string, seen: Seen): Promise<void> {
  const mine: HelperSendView = { kind: "busy", step: "start" };
  show(addr, mine);
  for (const until = Date.now() + ANSWER_MS; Date.now() < until; ) {
    const known = await shellSees(addr, seen, ASK_MS);
    if (viewOf(addr) !== mine) return;
    const up =
      known ||
      (await getConsoleStatus(addr, { quiet: true, timeoutMs: 5000 }).then(
        (s) => s.helperUp && !stillTheOld(s, seen),
        () => false,
      ));
    if (viewOf(addr) !== mine) return;
    if (!up) continue;
    recheckSoon(addr);
    const done: HelperSendView = { kind: "up" };
    show(addr, done);
    setTimeout(() => viewOf(addr) === done && show(addr, undefined), UP_NOTE_MS);
    return;
  }
  show(addr, { kind: "silent" });
  // Said wherever the person is by now; not beside the notice for a PS4 that went away altogether.
  if (!silenceNoticeFor(useHelperSilenceStore.getState(), addr)) pushNotice("warn", tr("firstrun_no_answer"));
}

/** Sends the helper to a PS4, as an Activity entry. False when it was not sent: the same one
 *  already runs, one is on its way, this device has to be let in first, or the person said no.
 *  Throws as `sendHelper` does ({@link useHelperSends} has it in words). */
export async function sendHelperTo(addr: string, name: string | undefined, opts: SendOptions): Promise<boolean> {
  if (viewOf(addr)?.kind === "busy") return false;
  show(addr, { kind: "busy", step: "check" });
  const port = opts.startLoader ? ELF_LOADER_PORT : (opts.port ?? usePayloadsStore.getState().helperPortFor(addr));
  const seen: Seen = { away: false, before: null, ours: null };
  const ps4 = name && name !== addr ? `${name} (${addr})` : addr;
  let why: string | undefined;
  const send = async (confirmed: boolean) => {
    const { start, finish } = useActivity.getState();
    const id = start("helper", name || addr, { addr });
    try {
      await deliver(addr, port, confirmed, opts.startLoader, seen.away, (text) => (why = text));
      finish(id, "done");
    } catch (e) {
      // In the app's words: this is also the message that pops up.
      finish(id, "failed", { error: why ?? (isLoaderClosed(e) && seen.away ? tr("helper_send_away") : helperSendError(tr, e)) });
      throw e;
    }
  };
  try {
    const may = await mayReplace(addr, ps4, opts.explained === true, seen);
    if (may === "no") {
      show(addr, undefined);
      return false;
    }
    try {
      await send(may === "confirmed");
    } catch (e) {
      // The engine knows of something this app did not see just before (another device started, a
      // newer helper): the same question, then once more.
      const refused = e instanceof EngineError && e.status === 409 && (e.reason === "helper_newer" || e.reason === "console_busy");
      if (!refused || may === "confirmed" || !asker) throw e;
      const newer = e.reason === "helper_newer";
      const ok = await asker.confirm({
        title: tr(newer ? "notif_helper_newer_title" : "mesh_busy_title"),
        body: newer ? tr("mesh_downgrade_body") : helperSendError(tr, e),
        details: [ps4],
        confirmLabel: tr(newer ? "mesh_downgrade_confirm" : "mesh_busy_confirm"),
        danger: true,
      });
      if (!ok) {
        show(addr, undefined);
        return false;
      }
      await send(true);
    }
  } catch (e) {
    const view = failure(e, port, seen.away, !!opts.startLoader, why);
    show(addr, view);
    if (view.kind === "closed" && view.port === ELF_LOADER_PORT && !opts.showsLoaderHelp) useLoaderHelp.setState({ ps4: { addr, name } });
    throw e;
  }
  logAction(`send helper (${opts.how})`);
  recheckSoon(addr);
  void awaitAnswer(addr, seen);
  return true;
}
