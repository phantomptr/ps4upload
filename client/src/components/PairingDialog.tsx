import { useEffect, useState, type FormEvent } from "react";
import { KeyRound, Loader2, Send } from "lucide-react";
import { helperSendError } from "../lib/errorText";
import { useConsolesStore } from "../state/consoles";
import { useConsoleRuntime } from "../state/consoleStatus";
import { sendHelperTo } from "../state/helperSend";
import { useTr } from "../state/lang";
import { usePairing } from "../state/pairing";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Spinner } from "./Spinner";

/** The button every "has not accepted this app yet" line carries. */
export function PairButton({ addr, size = "sm" }: { addr: string; size?: "sm" | "md" }) {
  const tr = useTr();
  return (
    <Button
      size={size}
      variant="primary"
      leftIcon={<KeyRound className="h-3.5 w-3.5" aria-hidden />}
      onClick={() => void usePairing.getState().openFor(addr)}
      data-testid="pair-open"
    >
      {tr("pair")}
    </Button>
  );
}

/** Mounted once in the shell: opens when the PS4 on show has not let this device in. */
export function PairingDialog() {
  const selected = useConsolesStore((s) => s.selected);
  const { light } = useConsoleRuntime(selected);
  const addr = usePairing((s) => s.addr);
  useEffect(() => {
    if (selected && light === "pairing") usePairing.getState().openByItself(selected);
  }, [selected, light]);
  return addr ? <PairingBody key={addr} addr={addr} /> : null;
}

function PairingBody({ addr }: { addr: string }) {
  const tr = useTr();
  const { why, busy, error, dismiss, retry, confirm, wait, noCode } = usePairing();
  const name = useConsolesStore((s) => s.consoles.find((c) => c.addr === addr)?.name);
  const [code, setCode] = useState("");
  const [codeError, setCodeError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [sent, setSent] = useState(false);
  const [sendError, setSendError] = useState<string | null>(null);

  // Allowed on another device, or its helper updated there: this one gets in by itself.
  useEffect(() => {
    if (why === "approval" || why === "closed") void wait();
  }, [why, wait]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (code.length !== 6) {
      setCodeError(tr("pair_code_empty"));
      return;
    }
    setCodeError(null);
    void confirm(code).then(() => setCode(""));
  };

  const send = async () => {
    setSending(true);
    setSendError(null);
    try {
      const went = await sendHelperTo(addr, name, { how: "pairing", explained: true });
      // The new helper lets in the app that sent it, some seconds after it starts (`wait` sees it).
      setSent(went);
    } catch (e) {
      setSendError(helperSendError(tr, e));
    } finally {
      setSending(false);
    }
  };

  const problem = codeError ?? error ?? sendError;
  const again = (
    <Button loading={busy} onClick={() => void retry()}>
      {tr("check_again")}
    </Button>
  );
  const close = (
    <Button variant="ghost" onClick={dismiss}>
      {tr("close")}
    </Button>
  );
  return (
    <Dialog
      title={tr("pair_title")}
      onClose={dismiss}
      titleIcon={<KeyRound className="h-4 w-4 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />}
      footer={
        <>
          {close}
          {why !== "code" && again}
          {why === "code" && (
            <Button variant="primary" type="submit" form="pair-form" loading={busy}>
              {tr("pair")}
            </Button>
          )}
          {why === "closed" && (
            <Button
              variant="primary"
              loading={sending}
              disabled={sent}
              leftIcon={<Send className="h-4 w-4" aria-hidden />}
              onClick={() => void send()}
              data-testid="pair-send-helper"
            >
              {tr("home_update_helper")}
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-3 text-sm" data-testid="pairing-dialog" data-why={why ?? ""}>
        {why === null && !error && <Spinner />}
        {why === "code" && (
          <form id="pair-form" onSubmit={submit} className="flex flex-col gap-3" noValidate>
            <p className="text-[var(--color-muted)]">{tr("pair_hint")}</p>
            <input
              className="min-h-12 w-48 self-center rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-center font-mono text-2xl font-semibold tracking-[0.25em] tabular-nums"
              value={code}
              onChange={(e) => setCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
              aria-label={tr("pair_code")}
              aria-invalid={problem ? true : undefined}
              inputMode="numeric"
              autoComplete="one-time-code"
              dir="ltr"
            />
            <button
              type="button"
              onClick={noCode}
              className="self-center text-xs font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
            >
              {tr("pair_no_code")}
            </button>
          </form>
        )}
        {why === "closed" && (
          <>
            <p className="font-medium">{tr("pair_closed_title")}</p>
            <p className="text-[var(--color-muted)]">{tr("pair_closed_body")}</p>
            <p className="text-xs text-[var(--color-muted)]">{tr("np_untested")}</p>
            {sent && (
              <p role="status" className="text-[var(--color-good)]">
                {tr("helper_sent")}
              </p>
            )}
          </>
        )}
        {why === "approval" && (
          <>
            <p className="flex items-center gap-2 font-medium" role="status">
              <Loader2 className="h-4 w-4 shrink-0 animate-spin" aria-hidden />
              {tr("pairing_waiting_approval")}
            </p>
            <p className="text-[var(--color-muted)]">{tr("pair_approval_body")}</p>
          </>
        )}
        {why === "blocked" && (
          <>
            <p className="font-medium">{tr("pairing_blocked_title")}</p>
            <p className="text-[var(--color-muted)]">{tr("pairing_blocked_body")}</p>
          </>
        )}
        {problem && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {problem}
          </p>
        )}
      </div>
    </Dialog>
  );
}
