// The live facts behind Play's setup checklist (playSetup.ts): the connection, who uses the PS4,
// that user's PlayStation Network state, this app's pairing and the user's own ticks. Re-read
// every few seconds while a screen shows it, so steps tick by themselves.

import { useCallback, useEffect, useRef, useState } from "react";

import { EngineError } from "../../../api/engine";
import { getHwInfo } from "../../../api/folderSizes";
import { npState, type NpState } from "../../../api/npSignin";
import { rpReadiness, rpSignedIn, type RpReadiness, type RpSignedIn } from "../../../api/remotePlay";
import { bootSecOf, clearSignInMark, signInMark, signInPhase } from "../../../lib/signInMark";
import { useDocumentVisible } from "../../../lib/visibility";
import { useConsoleRuntime } from "../../../state/consoleStatus";
import { log } from "../../../state/logs";
import { pairingStale, usePlaySetupMarks } from "../../../state/playSetup";
import { useRpPairing, useRpPairingStore } from "../../../state/rpPairing";
import { SETUP_ORDER, nextStep, playReady, setupProgress, setupStates, signInFacts } from "./playSetup";

/** How often the console is asked again while setting up. */
const POLL_MS = 5000;

/** Who uses the PS4: the engine's answer, or one made from the PS4's own facts for an engine from
 *  before it (then nobody is named, and no pairing is told apart). */
async function readSignedIn(addr: string, facts: RpReadiness): Promise<RpSignedIn> {
  try {
    return await rpSignedIn(addr, { quiet: true });
  } catch (e) {
    if (!(e instanceof EngineError && e.status === 404)) throw e;
    return {
      signedIn: facts.foreground > 0,
      userId: facts.foreground || null,
      name: "",
      hasAccount: !!facts.accountIdB64,
      paired: null,
      users: [],
    };
  }
}

interface Read {
  addr: string;
  user: RpSignedIn | null;
  slot: number;
  accountIdB64: string;
  np: NpState | null;
  bootSec: number | null;
}

const nothing = (addr: string): Read => ({ addr, user: null, slot: 0, accountIdB64: "", np: null, bootSec: null });

export function usePlaySetup(address: string | null | undefined, opts: { poll?: boolean } = {}) {
  const poll = opts.poll ?? true;
  const addr = address ?? "";
  const connected = useConsoleRuntime(addr || null).light === "up";
  const pairing = useRpPairing(addr || null);
  const on = usePlaySetupMarks((s) => !!s.on[addr]);
  const restOk = usePlaySetupMarks((s) => !!s.rest[addr]);
  const played = usePlaySetupMarks((s) => !!s.played[addr]);
  // A pairing the PS4 said it no longer knows counts as not paired: the pair step opens.
  const stale = usePlaySetupMarks((s) => pairingStale(s.stale, addr, pairing.chosen?.id));
  const paired = pairing.paired === true && !stale;
  const visible = useDocumentVisible();

  const [got, setGot] = useState<Read>(() => nothing(addr));
  // The last read's failure. The last good reading stays: one failed read must not undo the
  // steps done (and close a form with a PIN half typed).
  const [readError, setReadError] = useState<unknown>(null);
  const now = got.addr === addr ? got : nothing(addr);
  const seq = useRef(0);
  /** The PS4 a look is under way for. */
  const looking = useRef<string | null>(null);

  const refresh = useCallback(async () => {
    if (!addr) return;
    const mine = ++seq.current;
    looking.current = addr;
    await useRpPairingStore.getState().refresh(addr);
    if (!connected) {
      if (seq.current === mine) looking.current = null;
      return;
    }
    try {
      const facts = await rpReadiness(addr, { quiet: true });
      const user = await readSignedIn(addr, facts);
      const np = facts.slot > 0 ? await npState(addr, facts.slot, { quiet: true }).catch(() => null) : null;
      // When it started: only to tell whether it restarted since a sign-in.
      const bootSec = signInMark(addr) ? bootSecOf((await getHwInfo(addr, { quiet: true }).catch(() => null))?.uptimeS) : null;
      if (seq.current !== mine) return;
      setGot({ addr, user, slot: facts.slot, accountIdB64: facts.accountIdB64, np, bootSec });
      setReadError(null);
    } catch (e) {
      if (seq.current === mine) setReadError(e);
    } finally {
      if (seq.current === mine) looking.current = null;
    }
  }, [addr, connected]);

  // A different console starts from nothing.
  useEffect(() => {
    setReadError(null);
  }, [addr]);

  useEffect(() => {
    if (!poll || !visible || !addr) return;
    void refresh();
    const t = window.setInterval(() => {
      // A look that takes longer than this (Tailscale, a busy PS4) is let finish: a new one drops
      // what it reads, and no step would ever tick.
      if (looking.current !== addr) void refresh();
    }, POLL_MS);
    return () => window.clearInterval(t);
  }, [poll, visible, addr, refresh]);

  // The offline sign-in this app last ran here, and what became of it (lib/signInMark.ts). Read
  // from this device's storage on each render: the sign-in writes it, then asks for a refresh.
  const mark = addr ? signInMark(addr) : null;
  const read = connected ? now.user : null;
  const signIn = signInPhase(mark, read, now.bootSec);
  const signInWaitsRestart = signIn.kind === "restart" && (!read?.userId || read.userId >>> 0 === signIn.mark.uid >>> 0);
  const states = setupStates({ connected, read, np: now.np, paired, stale: pairing.paired === true && stale, on, restOk, played, signInWaitsRestart });

  // The console is back from its restart with that user signed in: the run is over.
  const signInOver = signIn.kind === "back" && states.signin === "ok";
  useEffect(() => {
    if (signInOver) clearSignInMark(addr);
  }, [signInOver, addr]);

  // What the steps read, in the app's log when it changes: a bug report then says which step was
  // open and why.
  const stepsLine = SETUP_ORDER.map((k) => `${k}=${states[k]}`).join(" ");
  const logged = useRef("");
  useEffect(() => {
    if (!poll || !addr || !connected || !now.user) return;
    const line = `${stepsLine} | last sign-in run: ${signIn.kind} | ${signInFacts(now.np)}`;
    if (logged.current === line) return;
    logged.current = line;
    log.info("play-setup", line);
  }, [poll, addr, connected, now.user, now.np, stepsLine, signIn.kind]);

  return {
    addr,
    connected,
    read,
    readError,
    /** The signed-in user's slot on the PS4 (0: nobody, or not known) and account ID (base64). */
    slot: now.slot,
    accountIdB64: now.accountIdB64,
    np: now.np,
    signIn,
    /** The offline sign-in this app last ran here, read whether the helper answers or not: after
     *  the restart it does not until the jailbreak and the helper go again. */
    signInMark: mark,
    states,
    next: nextStep(states),
    progress: setupProgress(states),
    ready: playReady(states),
    pairing,
    /** The PS4 no longer recognises the saved pairing. */
    stalePairing: pairing.paired === true && stale,
    refresh,
  };
}
