import { useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { Loader2, Play, Send } from "lucide-react";
import { downloadPayload, listPayloadSources, sendPayloadFile } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText, helperSendError } from "../lib/errorText";
import { faqLink } from "../lib/faq";
import { isLoaderClosed, startElfLoader, type LoaderStep } from "../lib/loaderStart";
import { ELF_LOADER_PORT, GOLDHEN_PORT } from "../lib/payloads";
import { track } from "../state/activity";
import { sendHelperTo } from "../state/helperSend";
import { useTr } from "../state/lang";
import { Button } from "./Button";

type Phase = { kind: "idle" } | { kind: "busy"; step: LoaderStep | "helper" } | { kind: "failed"; text: string };

const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/**
 * Shown when Send helper found nothing on port 9021 (the engine's `loader_closed`): with GoldHEN,
 * the ELF loader is started by sending it to GoldHEN's loader on 9090, then the helper goes to
 * 9021. Or the helper goes to 9090 itself. Nothing here probes a loader port: each press is a send.
 */
export function LoaderClosedCard({ addr, name, onSent }: { addr: string; name?: string; onSent: () => void }) {
  const tr = useTr();
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const busy = phase.kind === "busy";

  const sendHelper = async (port: number) => {
    setPhase({ kind: "busy", step: "helper" });
    try {
      const sent = await sendHelperTo(addr, name, { port, how: `loader help, port ${port}` });
      if (!live.current) return;
      setPhase({ kind: "idle" });
      if (sent) onSent();
    } catch (e) {
      if (!live.current) return;
      setPhase({ kind: "failed", text: port === ELF_LOADER_PORT && isLoaderClosed(e) ? tr("loader_closed_still") : helperSendError(tr, e) });
    }
  };

  const startWithGoldhen = async () => {
    setPhase({ kind: "busy", step: "send" });
    logAction("loader help: start the ELF loader through port 9090");
    try {
      await startElfLoader(
        addr,
        {
          sources: () => listPayloadSources(),
          download: (id) => downloadPayload(id),
          send: (a, path, port) => track("payload", "elfldr", { addr: a, detail: String(port) }, () => sendPayloadFile(a, path, port)),
          wait,
        },
        (step) => live.current && setPhase({ kind: "busy", step }),
      );
    } catch (e) {
      if (!live.current) return;
      setPhase({ kind: "failed", text: isLoaderClosed(e) ? tr("loader_closed_9090_closed") : errorText(tr, e) });
      return;
    }
    if (live.current) await sendHelper(ELF_LOADER_PORT);
  };

  const stepText = (step: LoaderStep | "helper") =>
    tr(
      step === "download"
        ? "loader_closed_downloading"
        : step === "send"
          ? "loader_closed_sending"
          : step === "wait"
            ? "loader_closed_waiting"
            : "loader_closed_helper",
    );

  return (
    <div
      className="flex flex-col gap-2 rounded-[var(--radius-field)] bg-[var(--color-warn-soft)] p-3 text-sm"
      data-testid="loader-closed"
      role="group"
      aria-label={tr("loader_closed_title")}
    >
      <p className="font-medium">{tr("loader_closed_title")}</p>
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" onClick={() => void startWithGoldhen()} disabled={busy}>
          {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
          {tr("loader_closed_start")}
        </Button>
      </div>
      <p className="text-xs text-[var(--color-muted)]">{tr("loader_closed_start_hint")}</p>
      <div>
        <Button variant="ghost" onClick={() => void sendHelper(GOLDHEN_PORT)} disabled={busy}>
          <Send className="h-4 w-4" aria-hidden />
          {tr("loader_closed_9090")}
        </Button>
      </div>
      <p>
        {tr("loader_closed_nexhen")}{" "}
        <Link to={faqLink("loader")} className="font-medium text-[var(--color-accent-bright)] underline">
          {tr("loader_closed_help")}
        </Link>
      </p>
      <p className="text-xs text-[var(--color-muted)]">{tr("loader_closed_fw")}</p>
      {busy && (
        <p role="status" className="flex items-center gap-2">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {stepText(phase.step)}
        </p>
      )}
      {phase.kind === "failed" && (
        <p role="alert" className="error-text text-[var(--color-bad)]">
          {phase.text}
        </p>
      )}
    </div>
  );
}
