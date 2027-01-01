import { useCallback, useEffect, useState } from "react";
import { LogIn, RefreshCw, Undo2 } from "lucide-react";
import { EngineError, needsNewerHelper, type Ps4User } from "../api/engine";
import { getHwInfo } from "../api/folderSizes";
import { foregroundSlot, npCheck, npFetch, npRestore, npSignin, npState, signInThere, type NpFileInfo, type NpState } from "../api/npSignin";
import { BrowserPick } from "./BrowserPick";
import { Button } from "./Button";
import { Card } from "./Card";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";
import { logAction } from "../lib/appLog";
import { isDesktopApp, pickPayload } from "../lib/desktop";
import { openLink } from "../lib/webLink";
import { errorText } from "../lib/errorText";
import { usePayloadsStore } from "../lib/payloads";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { SIGN_IN_14_FIRMWARE, bootSecOf, clearSignInMark, keepSignInMark, tooNewForSignIn14 } from "../lib/signInMark";
import { errorWords, useActivity } from "../state/activity";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { formatNumber } from "../lib/formatDate";
import { acceptFiles } from "../lib/platform";

/** Users › Sign in to PlayStation Network (offline): the user using the PS4 now, with the
 * PS4 keeping a backup of everything the sign-in changes first, and an undo. */
export function NpSigninCard({
  addr,
  users,
  name: givenName,
  onChanged,
}: {
  addr: string;
  users: Ps4User[] | null;
  /** That user's name, where the caller knows it and `users` does not. */
  name?: string;
  /** The sign-in was sent, or undone. */
  onChanged?: () => void;
}) {
  const tr = useTr();
  const [slot, setSlot] = useState<number | null>(null);
  const [state, setState] = useState<NpState | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [unsupported, setUnsupported] = useState(false);
  const [asking, setAsking] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setError("");
    try {
      const s = await foregroundSlot(addr);
      setSlot(s);
      setState(s > 0 ? await npState(addr, s) : null);
    } catch (e) {
      if (needsNewerHelper(e)) setUnsupported(true);
      else setError(errorText(tr, e));
    }
  }, [addr, tr]);

  useEffect(() => {
    void load();
  }, [load]);

  const name = users?.find((u) => u.slot === slot)?.name || givenName || "";
  const undo = async () => {
    if (!slot) return;
    setUndoing(false);
    setBusy(true);
    setError("");
    logAction(`np: undo sign-in slot ${slot}`);
    const { start, finish } = useActivity.getState();
    const act = start("np_restore", name || `slot ${slot}`, { addr });
    try {
      const r = await npRestore(addr, slot);
      finish(act, "done");
      clearSignInMark(addr);
      onChanged?.();
      setNotice(r.skipped > 0 ? tr("np_undone_skipped", { n: r.skipped }) : tr("np_undone"));
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
      void load();
    }
  };

  return (
    <Card
      title={tr("np_title")}
      actions={
        <Button variant="ghost" onClick={() => void load()}>
          <RefreshCw className="h-4 w-4" aria-hidden />
          {tr("np_check_again")}
        </Button>
      }
    >
      <div className="flex flex-col gap-3 text-sm">
        <p className="text-[var(--color-muted)]">{tr("np_intro")}</p>
        {unsupported && <p className="text-[var(--color-muted)]">{tr("users_unsupported")}</p>}
        {notice && <p className="text-[var(--color-good)]">{notice}</p>}
        {error && <ErrorCard words={error} onRetry={slot === null ? () => void load() : undefined} />}
        {!unsupported && slot === 0 && <p className="text-[var(--color-muted)]">{tr("np_no_foreground")}</p>}
        {state && (
          <ul className="flex flex-col gap-1">
            <li>{tr("np_user", { name: name || tr("users_slot", { slot: state.slot }) })}</li>
            <li className={state.activated ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}>
              {state.activated ? tr("np_activated_yes") : tr("np_activated_no")}
            </li>
            <li className={signInThere(state) ? "text-[var(--color-good)]" : "text-[var(--color-muted)]"}>
              {signInThere(state) ? tr("np_signed_in_yes", { id: state.onlineId || name || "?" }) : tr("np_signed_in_no")}
            </li>
            <li className="text-[var(--color-muted)]">{state.backup ? tr("np_backup_yes") : tr("np_backup_no")}</li>
          </ul>
        )}
        <p className="text-xs text-[var(--color-muted)]">{tr("np_untested")}</p>
        {state && (
          <div className="flex flex-wrap gap-2">
            <Button disabled={busy || !state.activated} onClick={() => setAsking(true)}>
              <LogIn className="h-4 w-4" aria-hidden />
              {tr("np_signin")}
            </Button>
            {state.backup && (
              <Button variant="ghost" disabled={busy} onClick={() => setUndoing(true)}>
                <Undo2 className="h-4 w-4" aria-hidden />
                {tr("np_undo")}
              </Button>
            )}
          </div>
        )}
      </div>
      {asking && state && (
        <SigninDialog
          addr={addr}
          slot={state.slot}
          uid={state.userId}
          name={name}
          onClose={() => setAsking(false)}
          onSent={() => {
            setAsking(false);
            onChanged?.();
            setNotice(tr("np_sent"));
            void load();
          }}
        />
      )}
      {undoing && (
        <Dialog title={tr("np_undo_title")} onClose={() => setUndoing(false)}>
          <p className="text-sm">{tr("np_undo_confirm")}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setUndoing(false)}>{tr("cancel")}</Button>
            <Button variant="danger" onClick={() => void undo()}>
              {tr("np_undo")}
            </Button>
          </div>
        </Dialog>
      )}
    </Card>
  );
}

/** A technical name, the same in every language. */
const SHA_LABEL = "SHA-256";

/** Where its file is, for a web browser when the site turns the app away. */
const RELEASES_URL = "https://github.com/earthonion/np-fake-signin/releases";

/** The sign-in file last picked on this device: used again while the site turns the app away. */
const LAST_FILE_KEY = "ps4upload.np_signin_file.v1";

type Picked = { path: string; tag: string; info: NpFileInfo };

function SigninDialog({
  addr,
  slot,
  uid,
  name,
  onClose,
  onSent,
}: {
  addr: string;
  slot: number;
  uid: number;
  name: string;
  onClose: () => void;
  onSent: () => void;
}) {
  const tr = useTr();
  const port = usePayloadsStore((s) => s.ports[addr] ?? null);
  const firmware = useConsoleRuntime(addr).status?.firmware;
  const [picked, setPicked] = useState<Picked | null>(null);
  const [phase, setPhase] = useState<"fetching" | "ready" | "sending" | "sent">("fetching");
  const [error, setError] = useState("");
  const [browserOnly, setBrowserOnly] = useState(false);

  const fetchNewest = useCallback(async () => {
    setPhase("fetching");
    setError("");
    setBrowserOnly(false);
    try {
      const f = await npFetch();
      setPicked({ path: f.path, tag: f.tag, info: f.info });
    } catch (e) {
      const turnedAway = e instanceof EngineError && e.reason === "browser_only";
      const last = turnedAway ? safeGetItem(LAST_FILE_KEY) : null;
      const info = last ? await npCheck(last, { quiet: true }).catch(() => null) : null;
      if (last && info?.knownGood) setPicked({ path: last, tag: "", info });
      else {
        setError(errorText(tr, e));
        setBrowserOnly(turnedAway);
      }
    }
    setPhase("ready");
  }, [tr]);

  useEffect(() => {
    void fetchNewest();
  }, [fetchNewest]);

  const pickFile = async () => {
    const path = await pickPayload(tr("np_pick_title"), tr("np_pick_filter"));
    if (path) await checkPicked(path);
  };
  const checkPicked = async (path: string) => {
    setError("");
    try {
      const info = await npCheck(path);
      setPicked({ path, tag: "", info });
      if (info.knownGood) safeSetItem(LAST_FILE_KEY, path);
    } catch (e) {
      setError(errorText(tr, e));
    }
  };

  const go = async () => {
    if (!picked) return;
    setPhase("sending");
    setError("");
    logAction(`np: sign in slot ${slot}`);
    const { start, finish } = useActivity.getState();
    const act = start("np_signin", name || `slot ${slot}`, { addr });
    try {
      // When the PS4 started, from before the send: Play › Set up tells by it when it restarted.
      const up = await getHwInfo(addr, { quiet: true }).catch(() => null);
      const bootSec = bootSecOf(up?.uptimeS);
      await npSignin(addr, slot, picked.path, port);
      keepSignInMark(addr, { uid, slot, name, bootSec, from: picked.tag || picked.info.knownGood ? "project" : "file", build14: picked.info.knownGood });
      finish(act, "done");
      setPhase("sent");
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
      setPhase("ready");
    }
  };

  const wrong = picked?.info.wrong ?? null;
  // A browser has no file window of the app's: its own sends the file to the engine first. Shown
  // where the download gave none, or one that must not go to a PS4.
  const pickInBrowser = !isDesktopApp() && phase === "ready" && (!picked || !!wrong);
  // Sent all the same when asked to (another payload may have changed what the PS4 says it is).
  const tooNew = !!picked?.info.knownGood && tooNewForSignIn14(firmware);
  return (
    <Dialog title={tr("np_dialog_title", { name: name || tr("users_slot", { slot }) })} onClose={phase === "sending" ? () => {} : phase === "sent" ? onSent : onClose}>
      <div className="flex flex-col gap-3 text-sm">
        {phase === "sent" ? (
          <>
            <p className="text-[var(--color-good)]">{tr("np_sent")}</p>
            <ol className="list-decimal ps-5">
              <li>{tr("np_after_restart")}</li>
              <li>{tr("np_after_jailbreak")}</li>
              <li>{tr("np_after_helper")}</li>
              <li>{tr("np_after_check")}</li>
            </ol>
            <div className="flex justify-end">
              <Button onClick={onSent}>{tr("close")}</Button>
            </div>
          </>
        ) : (
          <>
            <p>{tr("np_confirm")}</p>
            {phase === "fetching" && <p className="text-[var(--color-muted)]">{tr("np_fetching")}</p>}
            {picked && (
              <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
                <dt className="text-[var(--color-muted)]">{tr("np_file")}</dt>
                <dd className="break-all font-mono" dir="ltr">
                  {picked.info.file}
                  {picked.tag ? ` (${picked.tag})` : ""}
                </dd>
                <dt className="text-[var(--color-muted)]">{tr("np_size")}</dt>
                <dd dir="ltr">{tr("np_bytes", { n: formatNumber(picked.info.size) })}</dd>
                <dt className="text-[var(--color-muted)]">{SHA_LABEL}</dt>
                <dd className="break-all font-mono" dir="ltr">
                  {picked.info.sha256}
                </dd>
              </dl>
            )}
            {wrong && (
              <p role="alert" className="text-[var(--color-bad)]">
                {wrong.why === "ps5_build" ? tr("np_wrong_ps5") : tr("np_wrong_outdated", { version: wrong.version ?? "" })}
              </p>
            )}
            {tooNew && (
              <p role="alert" className="text-[var(--color-bad)]">
                {tr("np_firmware_too_new", { firmware: firmware ?? "", newest: SIGN_IN_14_FIRMWARE })}
              </p>
            )}
            {picked && !wrong && !picked.info.knownGood && <p className="text-[var(--color-warn)]">{tr("np_not_known")}</p>}
            <p className="text-xs text-[var(--color-muted)]">{tr("np_caveats")}</p>
            {error && (
              <p role="alert" className="error-text text-[var(--color-bad)]">
                {error}
              </p>
            )}
            {pickInBrowser && (
              <div className="flex flex-col gap-2">
                <p className="text-[var(--color-muted)]">{tr("np_web_pick")}</p>
                <BrowserPick accept={acceptFiles(".elf,.ELF")} onStaged={(paths) => void (paths[0] && checkPicked(paths[0]))} />
              </div>
            )}
            <div className="flex flex-wrap justify-end gap-2">
              {(browserOnly || pickInBrowser) && (
                <Button variant="ghost" onClick={() => void openLink(RELEASES_URL)}>
                  {tr("payloads_open_release")}
                </Button>
              )}
              {isDesktopApp() && (
                <Button variant="ghost" disabled={phase !== "ready"} onClick={() => void pickFile()}>
                  {tr("np_use_file")}
                </Button>
              )}
              <Button onClick={onClose} disabled={phase === "sending"}>
                {tr("cancel")}
              </Button>
              <Button variant="danger" disabled={phase !== "ready" || !picked || !!wrong} onClick={() => void go()}>
                {phase === "sending" ? tr("np_sending") : tr(tooNew ? "mesh_busy_confirm" : "np_signin")}
              </Button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}
