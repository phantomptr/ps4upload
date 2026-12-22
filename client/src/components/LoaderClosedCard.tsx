import { useId, useState } from "react";
import { Link } from "react-router";
import { Loader2, Play, Send } from "lucide-react";
import { downloadPayload, listPayloadSources, ownElfLoader, sendPayloadFile } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText, helperSendError } from "../lib/errorText";
import { faqLink } from "../lib/faq";
import { FIRMWARE_CHOICES, isLoaderClosed, startElfLoader, type LoaderStep } from "../lib/loaderStart";
import { ELF_LOADER_PORT } from "../lib/payloads";
import { track } from "../state/activity";
import { sendHelperTo } from "../state/helperSend";
import { useTr } from "../state/lang";
import { useLoaderChoice } from "../state/ps4Firmware";
import { Button } from "./Button";

type Phase = { kind: "idle" } | { kind: "busy"; step: LoaderStep | "helper" } | { kind: "failed"; text: string };

const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** The firmware picked where none of the ranges fits: no release is known to start there. */
const OTHER_FIRMWARE = "0.00";

/**
 * Shown when Send helper found nothing on port 9021 (the engine's `loader_closed`): with GoldHEN,
 * the ELF loader for this PS4's firmware is started by sending it to GoldHEN's loader on 9090, then
 * the helper goes to 9021. Where none is known to start, it says to use nexHEN and offers
 * nothing. Nothing here probes a loader port: each press is a send.
 */
export function LoaderClosedCard({
  addr,
  name,
  nexhen = false,
  onSent,
  onHelp,
}: {
  addr: string;
  name?: string;
  /** The person said nexHEN runs there (the setup steps): GoldHEN's way is left out. */
  nexhen?: boolean;
  onSent: () => void;
  /** The Help link was followed: a dialog around the card goes out of the way. */
  onHelp?: () => void;
}) {
  const tr = useTr();
  const id = useId();
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  // Leaving the screen stops nothing: it is kept, and shows how the send went when it is back.
  const busy = phase.kind === "busy";
  const [picked, setPicked] = useState<string | null>(null);
  const { known, choice } = useLoaderChoice(addr, picked);

  /** `started`: the ELF loader was sent just before. */
  const sendHelper = async (started: boolean) => {
    setPhase({ kind: "busy", step: "helper" });
    try {
      const sent = await sendHelperTo(addr, name, { port: ELF_LOADER_PORT, how: "loader help", showsLoaderHelp: true });
      setPhase({ kind: "idle" });
      if (sent) onSent();
    } catch (e) {
      setPhase({ kind: "failed", text: started && isLoaderClosed(e) ? tr("loader_closed_still") : helperSendError(tr, e) });
    }
  };

  const startWithGoldhen = async () => {
    setPhase({ kind: "busy", step: "send" });
    logAction("loader help: start the ELF loader through port 9090");
    try {
      await startElfLoader(
        addr,
        choice,
        {
          sources: () => listPayloadSources(),
          download: (id, tag) => downloadPayload(id, tag),
          own: () => ownElfLoader(),
          send: (a, path, port) => track("payload", "elfldr", { addr: a, detail: String(port) }, () => sendPayloadFile(a, path, port)),
          wait,
        },
        (step) => setPhase({ kind: "busy", step }),
      );
    } catch (e) {
      setPhase({ kind: "failed", text: isLoaderClosed(e) ? tr("loader_closed_9090_closed") : errorText(tr, e) });
      return;
    }
    await sendHelper(true);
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
      {!nexhen && !known && (
        <div className="flex flex-col gap-2" data-testid="loader-firmware">
          <p id={`${id}-fw`}>{tr("loader_fw_ask")}</p>
          <div className="flex flex-wrap gap-1.5" role="group" aria-labelledby={`${id}-fw`}>
            {FIRMWARE_CHOICES.map((c) => (
              <button key={c.firmware} type="button" className="chip min-h-9 px-3 text-xs" aria-pressed={picked === c.firmware} disabled={busy} onClick={() => setPicked(c.firmware)}>
                <span dir="ltr">{c.label}</span>
              </button>
            ))}
            <button type="button" className="chip min-h-9 px-3 text-xs" aria-pressed={picked === OTHER_FIRMWARE} disabled={busy} onClick={() => setPicked(OTHER_FIRMWARE)}>
              {tr("loader_fw_other")}
            </button>
          </div>
        </div>
      )}
      {!nexhen && choice.kind === "none" && (
        <p data-testid="loader-needs-nexhen">{tr("loader_need_nexhen")}</p>
      )}
      {!nexhen && (choice.kind === "tag" || choice.kind === "newest" || choice.kind === "own") && (
        <>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" onClick={() => void startWithGoldhen()} disabled={busy}>
              {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
              {tr("loader_closed_start")}
            </Button>
          </div>
          <p className="text-xs text-[var(--color-muted)]">{tr(choice.kind === "own" ? "loader_closed_own_hint" : "loader_closed_start_hint")}</p>
        </>
      )}
      <p>
        {tr("loader_closed_nexhen")}{" "}
        <Link to={faqLink("loader")} onClick={onHelp} className="font-medium text-[var(--color-accent-bright)] underline">
          {tr("loader_closed_help")}
        </Link>
      </p>
      <div>
        <Button variant="ghost" onClick={() => void sendHelper(false)} disabled={busy}>
          <Send className="h-4 w-4" aria-hidden />
          {tr("loader_closed_again")}
        </Button>
      </div>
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
