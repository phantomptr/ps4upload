/** A saved PS4 that does not answer: what may be the matter, and the way on. "Look for it" finds it
 *  again when the router gave it another address, and Wake wakes one in rest mode. */
import { useState } from "react";
import { Search } from "lucide-react";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { switchTo, useMovedStore } from "../layout/MovedConsoleBanner";
import { clearHelperSend } from "../state/helperSend";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { lookForConsole, type LookResult } from "../state/lookForConsole";
import { Button } from "./Button";
import { WakeSignIn } from "./WakeSignIn";

export function ConsoleAway({
  addr,
  text,
  wake = false,
  main = true,
  onMoved,
}: {
  addr: string;
  text: string;
  /** With Wake & sign in. */
  wake?: boolean;
  /** Its button is the page's main one. */
  main?: boolean;
  /** The app uses it at `to` now. */
  onMoved?: (to: string) => void;
}) {
  const tr = useTr();
  const [looking, setLooking] = useState(false);
  const [result, setResult] = useState<LookResult | null>(null);
  const [error, setError] = useState<unknown>(null);
  const moving = useMovedStore((s) => s.moving);
  const moveError = useMovedStore((s) => s.error);

  const look = async () => {
    setLooking(true);
    setResult(null);
    setError(null);
    logAction("look for a PS4 that does not answer");
    try {
      setResult(await lookForConsole(addr));
    } catch (e) {
      setError(e);
    } finally {
      setLooking(false);
    }
  };
  const to = result?.kind === "moved" || result?.kind === "maybe" ? result.to : null;

  return (
    <div className="flex flex-col items-start gap-2 text-sm" data-testid="console-away">
      <p className="text-[var(--color-muted)]">{text}</p>
      {!to && (
        <Button variant={main ? "primary" : "secondary"} loading={looking} leftIcon={<Search className="h-4 w-4" aria-hidden />} onClick={() => void look()} data-testid="console-look">
          {tr(looking ? "finding" : "console_look")}
        </Button>
      )}
      {result && (
        <p role="status" data-testid="console-look-result">
          {result.kind === "there" && (result.resting ? `${tr("v5_home_rest_mode")}. ${tr("power_wake_ps4_hint")}` : tr("console_look_there"))}
          {result.kind === "none" && (result.why ? tr(result.why.key, result.why.params) : tr("console_look_none"))}
          {result.kind === "moved" && `${tr("moved_console_title", { to: result.to })} ${tr("moved_console_body", { from: addr })}`}
          {result.kind === "maybe" && tr("console_look_maybe", { to: result.to })}
        </p>
      )}
      {to && (
        <Button
          variant="primary"
          loading={moving}
          onClick={() =>
            void switchTo(addr, to).then(() => {
              if (useConsolesStore.getState().consoles.some((c) => c.addr === addr)) return;
              clearHelperSend(addr);
              onMoved?.(to);
            })
          }
        >
          {tr("moved_console_switch", { to })}
        </Button>
      )}
      {(error !== null || (to && moveError !== null)) && (
        <p role="alert" className="error-text text-[var(--color-bad)]">
          {errorText(tr, error ?? moveError)}
        </p>
      )}
      {wake && <WakeSignIn addr={addr} />}
    </div>
  );
}
