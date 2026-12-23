import { useId, useState } from "react";
import { Link } from "react-router";
import { Play, Send } from "lucide-react";
import { faqLink } from "../lib/faq";
import { FIRMWARE_CHOICES, type LoaderChoice } from "../lib/loaderStart";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { sendHelperTo } from "../state/helperSend";
import { useTr } from "../state/lang";
import { useLoaderChoice } from "../state/ps4Firmware";
import { Button } from "./Button";

/** The firmware picked where none of the ranges fits: no release is known to start there. */
const OTHER_FIRMWARE = "0.00";

/**
 * Shown when Send helper found nothing on port 9021 (the engine's `loader_closed`): with GoldHEN,
 * the ELF loader for this PS4's firmware is started by sending it to GoldHEN's loader on 9090, then
 * the helper goes to 9021. Where none is known to start, it says to use nexHEN and offers
 * nothing. Nothing here probes a loader port: each press is a send. How it goes is said where this
 * is shown (components/HelperSendStatus), and once it worked, the next Send helper does both.
 */
export function LoaderClosedCard({
  addr,
  name,
  nexhen,
  why,
  onHelp,
}: {
  addr: string;
  name?: string;
  /** The person says nexHEN runs there: GoldHEN's way is left out. As kept for this PS4 unless given. */
  nexhen?: boolean;
  /** Why starting the ELF loader did not work, when it was tried. */
  why?: string;
  /** The Help link was followed: a dialog around the card goes out of the way. */
  onHelp?: () => void;
}) {
  const tr = useTr();
  const id = useId();
  const said = usePayloadsStore((s) => s.said[addr]);
  const [picked, setPicked] = useState<string | null>(said?.firmware ?? null);
  const { known, choice } = useLoaderChoice(addr, picked);
  const withNexhen = nexhen ?? said?.runs === "nexhen";

  const send = (startLoader?: LoaderChoice) => {
    if (picked && !known) usePayloadsStore.getState().say(addr, { firmware: picked });
    void sendHelperTo(addr, name, { port: ELF_LOADER_PORT, how: "loader help", showsLoaderHelp: true, startLoader }).catch(() => undefined);
  };

  return (
    <div
      className="flex flex-col gap-2 rounded-[var(--radius-field)] bg-[var(--color-warn-soft)] p-3 text-sm"
      data-testid="loader-closed"
      role="group"
      aria-label={tr("loader_closed_title")}
    >
      <p className="font-medium">{tr("loader_closed_title")}</p>
      {why && (
        <p role="alert" className="error-text text-[var(--color-bad)]">
          {why}
        </p>
      )}
      {!withNexhen && !known && (
        <div className="flex flex-col gap-2" data-testid="loader-firmware">
          <p id={`${id}-fw`}>{tr("loader_fw_ask")}</p>
          <div className="flex flex-wrap gap-1.5" role="group" aria-labelledby={`${id}-fw`}>
            {[...FIRMWARE_CHOICES, { label: null, firmware: OTHER_FIRMWARE }].map((c) => (
              <button key={c.firmware} type="button" className="chip min-h-9 px-3 text-xs" aria-pressed={picked === c.firmware} onClick={() => setPicked(c.firmware)}>
                {c.label === null ? tr("loader_fw_other") : <span dir="ltr">{c.label}</span>}
              </button>
            ))}
          </div>
        </div>
      )}
      {!withNexhen && choice.kind === "none" && <p data-testid="loader-needs-nexhen">{tr("loader_need_nexhen")}</p>}
      {!withNexhen && (choice.kind === "tag" || choice.kind === "newest" || choice.kind === "own") && (
        <>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" onClick={() => send(choice)} leftIcon={<Play className="h-4 w-4" aria-hidden />}>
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
        <Button variant="ghost" onClick={() => send()} leftIcon={<Send className="h-4 w-4" aria-hidden />}>
          {tr("loader_closed_again")}
        </Button>
      </div>
    </div>
  );
}
