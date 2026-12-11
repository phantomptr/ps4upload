import { Button } from "../../components";
import { SendHelperHere } from "../../components/SendHelperHere";
import { refusalContext } from "../../lib/rpRefusals";
import { useConsolesStore } from "../../state/consoles";
import { useConsoleStatusStore } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";

/**
 * What to check first when the PS4 refused to start Remote Play, from what the app knows about
 * the consoles: the helper not running on this one, this one only just answering again, or
 * another saved console being the one that answers. Nothing when none of that is so; the
 * refusal's own words and code stay in the card above and below this.
 */
export function RefusalHints({ addr, name, onRetry }: { addr: string; name: string; onRetry: () => void }) {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const byAddr = useConsoleStatusStore((s) => s.byAddr);
  const ctx = refusalContext(addr, consoles, byAddr);
  const other = ctx.answering;
  const otherName = other ? other.name || other.addr : "";
  if (!ctx.helperDown && !ctx.justBack && !other) return null;
  return (
    <div className="mb-2 space-y-2" data-testid="rp-refusal-hints">
      {ctx.helperDown && (
        <div data-testid="rp-refusal-helper">
          <p>
            {tr(
              "rp_refused_helper_down",
              { name },
              `PS4Upload's helper is not running on ${name}. If the PS4 restarted, or you ran the jailbreak again, send the helper first, then try again.`,
            )}
          </p>
          <div className="mt-1">
            <SendHelperHere addr={addr} name={name} />
          </div>
        </div>
      )}
      {ctx.justBack && (
        <p data-testid="rp-refusal-just-back">
          {tr(
            "rp_refused_just_back",
            { name },
            `${name} was not answering a few minutes ago. It may still be starting up or recovering. If it keeps refusing, restart it fully (not rest mode) and try again.`,
          )}
        </p>
      )}
      {other && (
        <div data-testid="rp-refusal-other">
          <p>
            {tr(
              "rp_refused_other_console",
              { name, other: otherName },
              `Play is set to ${name}, but ${otherName} is the console that answers now.`,
            )}
          </p>
          <Button
            size="sm"
            className="mt-1"
            onClick={() => useConsolesStore.getState().select(other.addr)}
            data-testid="rp-refusal-switch"
          >
            {tr("rp_refused_switch", { other: otherName }, `Switch to ${otherName}`)}
          </Button>
        </div>
      )}
      <Button size="sm" variant="secondary" onClick={onRetry} data-testid="rp-refusal-retry">
        {tr("rp_refused_try_again", undefined, "Try again")}
      </Button>
    </div>
  );
}
