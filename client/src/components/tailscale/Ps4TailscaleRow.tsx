import { useId, useState } from "react";
import { ChevronDown, Globe } from "lucide-react";
import clsx from "clsx";
import { useTr } from "../../state/lang";
import { consoleOnTailnet, useTailnet, viaText } from "../../state/tailnet";
import { Badge } from "../Badge";
import { Ps4Tailscale } from "./Ps4Tailscale";

/** A PS4's Connection card: how it is reached when that is Tailscale, and (with its helper up)
 *  "Tailscale for this PS4", folded away until it is opened. */
export function Ps4TailscaleRow({ addr, ready }: { addr: string; ready: boolean }) {
  const tr = useTr();
  const at = consoleOnTailnet(useTailnet(), addr);
  const via = viaText(tr, at);
  const [open, setOpen] = useState(false);
  const id = useId();
  if (!ready && !via) return null;
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        {ready && (
          <button
            type="button"
            className="inline-flex min-h-8 items-center gap-2 text-sm font-medium"
            aria-expanded={open}
            aria-controls={id}
            onClick={() => setOpen((v) => !v)}
            data-testid="ps4-tailscale-toggle"
          >
            <Globe className="h-4 w-4 text-[var(--color-accent-bright)]" aria-hidden />
            {tr("tn_title_ps4")}
            <ChevronDown className={clsx("h-4 w-4 text-[var(--color-muted)] transition-transform", open && "rotate-180")} aria-hidden />
          </button>
        )}
        {via && (
          <Badge size="sm" tone="accent">
            {via}
          </Badge>
        )}
      </div>
      <div id={id}>{ready && open && <Ps4Tailscale host={addr} />}</div>
    </div>
  );
}
