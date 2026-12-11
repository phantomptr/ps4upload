import { useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "../Button";
import { useOnChange } from "../../lib/useOnChange";
import { useTr } from "../../state/lang";
import { parseExtraEndpoints, type TailnetEnable, type TailnetExtraEndpoints } from "../../api/tailnet";

/** What is wrong with the typed addresses, in words ("" when they are fine). */
export function endpointsProblem(tr: ReturnType<typeof useTr>, text: string): string {
  const p = parseExtraEndpoints(text);
  if (p.ok) return "";
  if (p.err === "ipv6") return tr("tn_xep_ipv6");
  if (p.err === "not_public")
    return tr("tn_xep_not_public", { addr: p.item ?? "" });
  if (p.err === "too_many") return tr("tn_xep_too_many");
  return tr("tn_xep_bad");
}

/** "Extra public address (advanced)", none by default: for a home router that never lets
 *  Tailscale connect directly, the user forwards a UDP port on a server they control to this PS4's
 *  Tailscale port and enters that server's address; the PS4 then offers it to its devices as one
 *  more way to reach it directly. Folded away unless set. Nothing for an older helper. */
export function ExtraEndpointsSection({
  endpoints,
  udpPort,
  lanAddr,
  busy,
  onSave,
}: {
  endpoints: TailnetExtraEndpoints | undefined;
  /** The PS4's Tailscale UDP port (0 while unknown). */
  udpPort: number;
  /** The PS4's address on the home network. */
  lanAddr: string;
  busy: boolean;
  onSave: (opts: TailnetEnable) => void;
}) {
  const tr = useTr();
  const saved = endpoints?.list ?? "";
  const [text, setText] = useState(saved);
  const [open, setOpen] = useState(saved !== "");
  useOnChange(saved, () => setText(saved));
  if (!endpoints) return null;
  const parsed = parseExtraEndpoints(text);
  const problem = endpointsProblem(tr, text);
  const changed = parsed.ok && parsed.list !== saved;
  const port = udpPort > 0 ? udpPort : 41641;
  return (
    <div className="mt-1 flex flex-col gap-1 border-t border-[var(--glass-edge)] pt-2 text-xs" data-testid="tailnet-xep">
      <button
        type="button"
        className="flex items-center gap-1 self-start font-semibold"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        data-testid="tailnet-xep-toggle"
      >
        {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
        {tr("tn_xep_title")}
      </button>
      {open ? (
        <>
          <p className="text-[var(--color-muted)]" data-testid="tailnet-xep-help">
            {tr("tn_xep_help", { target: `${lanAddr}:${port}` })}
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <input
              className="min-w-[10rem] flex-1 rounded border border-[var(--glass-edge)] bg-transparent px-2 py-1"
              value={text}
              placeholder="203.0.113.5:40000"
              inputMode="text"
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              disabled={busy}
              aria-label={tr("tn_xep_title")}
              onChange={(e) => setText(e.target.value)}
              data-testid="tailnet-xep-list"
            />
            <Button
              size="sm"
              variant="secondary"
              disabled={busy || !changed}
              onClick={() => parsed.ok && onSave({ extra_endpoints: parsed.list })}
              data-testid="tailnet-xep-save"
            >
              {tr("tn_ports_save")}
            </Button>
          </div>
          {problem ? (
            <p className="text-[var(--color-bad)]" data-testid="tailnet-xep-problem">
              {problem}
            </p>
          ) : null}
          {saved ? (
            <p className="text-[var(--color-muted)]" data-testid="tailnet-xep-hits">
              {tr("tn_xep_hits", { n: endpoints.hits })}
            </p>
          ) : null}
        </>
      ) : null}
    </div>
  );
}
