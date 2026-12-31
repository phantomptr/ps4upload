/** The button that sends the helper to a PS4, and how that send goes (state/helperSend): one body
 *  for every place that has it, so a press never looks like it did nothing. */
import { useEffect, useState, type ReactNode } from "react";
import { Link } from "react-router";
import { CheckCircle2, Loader2, RefreshCw, Send } from "lucide-react";
import { faqLink } from "../lib/faq";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { recheckSoon } from "../state/consoleStatus";
import { clearHelperSend, sendHelperTo, useHelperSend, type HelperSendStep } from "../state/helperSend";
import { useTr } from "../state/lang";
import { Button, type ButtonProps } from "./Button";
import { ConsoleAway } from "./ConsoleAway";
import { LoaderClosedCard } from "./LoaderClosedCard";
import { leaveField } from "./LoaderPortChoice";

const STEP_KEY: Record<HelperSendStep, string> = {
  check: "checking",
  loader_download: "loader_closed_downloading",
  loader_send: "loader_closed_sending",
  loader_send_raw: "loader_closed_sending_raw",
  loader_wait: "loader_closed_waiting",
  helper: "loader_closed_helper",
  start: "helper_sent",
};

export interface HelperSendButtonProps extends Pick<ButtonProps, "size" | "variant" | "className"> {
  addr: string;
  name?: string;
  /** Where it is, for the app's log. */
  how: string;
  /** "Send helper" unless said. */
  label?: string;
  /** The place shows {@link HelperSendStatus} with `loaderHelp`: no dialog then. */
  showsLoaderHelp?: boolean;
  /** The person was told already that it restarts the helper for the device using it. */
  explained?: boolean;
  icon?: ReactNode;
  testId?: string;
}

export function HelperSendButton({ addr, name, how, label, showsLoaderHelp, explained, icon, testId, variant = "primary", ...rest }: HelperSendButtonProps) {
  const tr = useTr();
  const view = useHelperSend(addr);
  const busy = view?.kind === "busy";
  // The card under it has the button that helps then (starting the ELF loader).
  const beside = view?.kind === "closed" && !!showsLoaderHelp;
  return (
    <Button
      {...rest}
      variant={beside ? "secondary" : variant}
      loading={busy}
      disabled={busy || view?.kind === "held"}
      leftIcon={icon ?? <Send className="h-4 w-4" aria-hidden />}
      onClick={() => {
        // The port may still be being typed.
        leaveField();
        void sendHelperTo(addr, name, { how, showsLoaderHelp, explained }).catch(() => undefined);
      }}
      data-testid={testId}
    >
      {busy ? tr(view.step === "start" ? "helper_starting" : "sending_helper") : (label ?? tr("send_helper"))}
    </Button>
  );
}

/** Seconds until `until`; forgets the wait when it is over: the button works again, and nothing is
 *  sent by itself. */
function useSecondsLeft(addr: string, until: number | null): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (until === null) return;
    const id = setInterval(() => {
      if (Date.now() >= until) clearHelperSend(addr);
      else setNow(Date.now());
    }, 1000);
    return () => clearInterval(id);
  }, [addr, until]);
  return until === null ? 0 : Math.max(1, Math.ceil((until - now) / 1000));
}

export function HelperSendStatus({
  addr,
  name,
  loaderHelp = false,
  nexhen,
  onHelp,
}: {
  addr: string;
  name?: string;
  /** Says here how to start the ELF loader; else the shell's dialog does (HelperSendDialogs). */
  loaderHelp?: boolean;
  /** Passed on to LoaderClosedCard. */
  nexhen?: boolean;
  onHelp?: () => void;
}) {
  const tr = useTr();
  const view = useHelperSend(addr);
  const seconds = useSecondsLeft(addr, view?.kind === "held" ? view.until : null);
  if (!view) return null;
  switch (view.kind) {
    case "busy":
      return (
        <p role="status" className="flex items-start gap-2 text-sm" data-testid="helper-send-step" data-step={view.step}>
          <Loader2 className="mt-0.5 h-4 w-4 shrink-0 animate-spin" aria-hidden />
          {tr(STEP_KEY[view.step])}
        </p>
      );
    case "up":
      return (
        <p role="status" className="flex items-start gap-2 text-sm text-[var(--color-good)]">
          <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" aria-hidden />
          {tr("health_helper_ok")}
        </p>
      );
    case "held":
      // (Not read out every second.)
      return (
        <p className="text-sm text-[var(--color-muted)]" data-testid="helper-send-held">
          {tr("helper_send_wait", { seconds })}
        </p>
      );
    case "away":
      return <ConsoleAway addr={addr} text={tr("helper_send_away")} />;
    case "closed":
      if (view.port === ELF_LOADER_PORT) return loaderHelp ? <LoaderClosedCard addr={addr} name={name} nexhen={nexhen} why={view.why} onHelp={onHelp} /> : null;
      return (
        <div className="flex flex-col items-start gap-2 text-sm" data-testid="helper-port-closed">
          <p role="alert" className="text-[var(--color-bad)]">
            {tr("helper_port_closed", { port: view.port })}
          </p>
          <Button
            size="sm"
            onClick={() => {
              usePayloadsStore.getState().setHelperPort(addr, ELF_LOADER_PORT);
              void sendHelperTo(addr, name, { how: "port 9021 instead", showsLoaderHelp: loaderHelp }).catch(() => undefined);
            }}
          >
            {tr("helper_port_use")}
          </Button>
        </div>
      );
    case "silent":
      return (
        <div className="flex flex-col items-start gap-2 text-sm" data-testid="helper-send-silent">
          <p role="alert" className="text-[var(--color-warn)]">
            {tr("firstrun_no_answer")}
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <Button
              size="sm"
              leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />}
              onClick={() => {
                clearHelperSend(addr);
                recheckSoon(addr);
              }}
            >
              {tr("check_again")}
            </Button>
            <Link to={faqLink("loader")} onClick={onHelp} className="font-medium text-[var(--color-accent-bright)] underline">
              {tr("loader_closed_help")}
            </Link>
          </div>
        </div>
      );
    case "failed":
      return (
        <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
          {view.text}
        </p>
      );
  }
}
