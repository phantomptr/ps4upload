// Signing in to a cloud drive, on the service's own page: the app never sees the password.

import { useCallback, useEffect, useRef, useState } from "react";
import { CheckCircle2, ExternalLink, RotateCcw } from "lucide-react";

import { cancelCloudSignIn, cloudSignInStatus, EngineError, finishCloudSignIn, startCloudSignIn, type SignIn } from "../api/engine";
import { Button, Spinner } from "../components";
import { QrCode } from "../components/QrCode";
import { explainError, explainReason, plainText } from "../lib/errorText";
import { openLink } from "../lib/webLink";
import { useTr } from "../state/lang";

const POLL_MS = 2000;
/** A sign-in the engine no longer has. */
const ENDED: SignIn = { status: "expired", reason: "cloud_expired", error: "", hint: "" };

/** A start or a finish that did not go well, as a sign-in that failed, with the engine's reason. */
export function failedSignIn(e: unknown): SignIn {
  if (e instanceof EngineError && e.reason) return { status: "failed", reason: e.reason, error: e.message, hint: "" };
  const p = explainError(e);
  return { status: "failed", reason: "", error: p.details, hint: "", key: p.key };
}

export function CloudSignInView({
  service,
  state,
  busy,
  onOpen,
  onFinish,
  onRetry,
}: {
  service: string;
  state: SignIn;
  busy: boolean;
  onOpen: (url: string) => void;
  onFinish: (pasted: string) => void;
  onRetry: () => void;
}) {
  const tr = useTr();
  const [pasted, setPasted] = useState("");
  if (state.status === "none")
    return (
      <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]" role="status">
        <Spinner /> {tr("cloud_preparing")}
      </p>
    );
  if (state.status === "done")
    return (
      <p className="flex items-center gap-2 text-sm text-[var(--color-good)]" role="status">
        <CheckCircle2 className="h-4 w-4" aria-hidden />
        {state.account ? tr("cloud_signed_in_as", { account: state.account }) : tr("cloud_signed_in")}
      </p>
    );
  if (state.status !== "waiting") {
    const words = state.key ? { key: state.key, details: state.error } : explainReason(state.reason, state.error);
    return (
      <div className="flex flex-col items-start gap-2" role="alert">
        <p className="whitespace-pre-line text-sm text-[var(--color-bad)]">{plainText(tr, words)}</p>
        <Button onClick={onRetry} disabled={busy}>
          <RotateCcw className="h-4 w-4" aria-hidden />
          {tr("cloud_sign_in_again")}
        </Button>
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-3" data-testid="cloud-sign-in">
      <p className="text-sm">{tr("cloud_open_page", { service })}</p>
      {state.userCode && (
        <p className="text-sm">
          {tr("cloud_enter_code")}{" "}
          <code className="select-all rounded bg-[var(--color-surface-2)] px-2 py-1 font-mono text-base" dir="ltr">
            {state.userCode}
          </code>
        </p>
      )}
      <div>
        <Button variant="primary" onClick={() => onOpen(state.url)} data-testid="cloud-open">
          <ExternalLink className="h-4 w-4" aria-hidden />
          {tr("tn_open_link")}
        </Button>
      </div>
      {state.qr && (
        <div className="flex flex-col gap-1">
          <p className="text-xs text-[var(--color-muted)]">{tr("tn_scan")}</p>
          <QrCode text={state.qr} label={state.url} size={160} testId="cloud-qr" />
        </div>
      )}
      {state.paste && (
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (pasted.trim()) onFinish(pasted.trim());
          }}
        >
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-[var(--color-muted)]">
              {tr(state.kind === "paste" ? "cloud_paste_code" : "cloud_paste_address")}
            </span>
            <input
              className="min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
              value={pasted}
              autoComplete="off"
              spellCheck={false}
              onChange={(e) => setPasted(e.target.value)}
              data-testid="cloud-paste"
              dir="ltr"
            />
          </label>
          <div>
            <Button type="submit" disabled={!pasted.trim() || busy}>
              {tr("cloud_paste_go")}
            </Button>
          </div>
        </form>
      )}
      <p className="flex items-center gap-2 text-xs text-[var(--color-muted)]" role="status">
        <Spinner /> {tr("cloud_waiting")}
      </p>
    </div>
  );
}

/** Starts the sign-in of the saved cloud drive `id`, follows it, and says when it is done. */
export function CloudSignIn({ id, service, onDone }: { id: string; service: string; onDone: () => void }) {
  const tr = useTr();
  const [state, setState] = useState<SignIn>({ status: "none" });
  const [busy, setBusy] = useState(false);
  const doneRef = useRef(onDone);
  const trRef = useRef(tr);
  useEffect(() => {
    doneRef.current = onDone;
    trRef.current = tr;
  });
  const start = useCallback(async () => {
    setBusy(true);
    try {
      setState(await startCloudSignIn(id, trRef.current("cloud_tab_done"), trRef.current("cloud_tab_failed")));
    } catch (e) {
      setState(failedSignIn(e));
    } finally {
      setBusy(false);
    }
  }, [id]);

  // One sign-in per visit; leaving ends one nobody finished.
  const finished = useRef(false);
  useEffect(() => {
    finished.current = false;
    void start();
    return () => {
      if (!finished.current) void cancelCloudSignIn(id, { quiet: true }).catch(() => {});
    };
  }, [id, start]);

  const waiting = state.status === "waiting";
  useEffect(() => {
    if (!waiting) return;
    let gone = false;
    const t = setInterval(() => {
      // A missed answer is asked for again: the sign-in goes on in the engine.
      cloudSignInStatus(id, { quiet: true }).then(
        // None any more (the engine started again, or another page ended it): over, start again.
        (s) => !gone && setState(s.status === "none" ? ENDED : s),
        () => {},
      );
    }, POLL_MS);
    return () => {
      gone = true;
      clearInterval(t);
    };
  }, [waiting, id]);

  useEffect(() => {
    if (state.status !== "done") return;
    finished.current = true;
    doneRef.current();
  }, [state.status]);

  return (
    <CloudSignInView
      service={service}
      state={state}
      busy={busy}
      onOpen={(url) => void openLink(url)}
      onRetry={() => void start()}
      onFinish={(pasted) => {
        setBusy(true);
        finishCloudSignIn(id, pasted)
          .then(setState, (e: unknown) => setState(failedSignIn(e)))
          .finally(() => setBusy(false));
      }}
    />
  );
}
