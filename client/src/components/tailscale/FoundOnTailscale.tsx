import { useEffect, useState } from "react";
import { Globe, Plus } from "lucide-react";
import { tailnetConsoles, toOffer, type FoundConsole } from "../../api/tailnet";
import { useConsolesStore } from "../../state/consoles";
import { useTr } from "../../state/lang";
import { useTailnet, useTailnetStore } from "../../state/tailnet";
import { Button } from "../Button";

/** How often an open screen looks again (the engine keeps its last minute's look). */
const LOOK_MS = 60_000;

/** Puts a PS4 met on Tailscale on the list: at its home address when one is known (so home is used
 *  at home), else at its Tailscale one. The engine learns the pair either way. */
export async function addOnTailscale(ip: string, lanHost: string | null, tailnetName: string): Promise<void> {
  const addr = lanHost ?? ip;
  useConsolesStore.getState().add(addr, tailnetName.split(".")[0].replace(/-ps4u(-\d+)?$/, ""));
  // Best effort: without it the PS4 is still reached at the address just added.
  await useTailnetStore.getState().run("remember", { host: addr, ip, name: tailnetName }).catch(() => undefined);
}

/** Connection: the PS4s on this device's Tailscale network that are not on its list. Nothing while
 *  this device is not on Tailscale, or when there are none. */
export function FoundOnTailscale({ panel = false, onAdded }: { /** A card of its own on the page. */ panel?: boolean; onAdded?: () => void }) {
  const tr = useTr();
  const st = useTailnet();
  const consoles = useConsolesStore((s) => s.consoles);
  const [found, setFound] = useState<FoundConsole[]>([]);
  const on = !!st && (st.backend === "system" || (st.backend === "builtin" && st.state === "running"));
  useEffect(() => {
    if (!on) return;
    let live = true;
    const look = () => {
      if (document.hidden) return;
      tailnetConsoles().then(
        (c) => live && setFound(c),
        () => undefined,
      );
    };
    look();
    const id = setInterval(look, LOOK_MS);
    return () => {
      live = false;
      clearInterval(id);
    };
  }, [on]);
  const offer = on ? toOffer(found, consoles.map((c) => c.addr)) : [];
  if (offer.length === 0) return null;
  return (
    <section
      className={panel ? "surface-panel flex flex-col gap-2 p-4 sm:p-5" : "mt-3 flex flex-col gap-2"}
      data-testid="found-on-tailscale"
      aria-label={tr("cs_ts_found_title")}
    >
      <h3 className="flex items-center gap-2 text-sm font-semibold">
        <Globe className="h-4 w-4 text-[var(--color-accent-bright)]" aria-hidden />
        {tr("cs_ts_found_title")}
      </h3>
      <ul className="flex flex-col gap-2">
        {offer.map((c) => (
          <li
            key={c.tailnet_ip}
            className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 rounded-[var(--radius-field)] bg-[var(--color-surface)] px-3 py-2"
          >
            <span className="flex min-w-0 flex-1 basis-40 flex-col gap-1">
              <span className="min-w-0 truncate text-sm">
                {c.name ? `${c.name} · ` : ""}
                <span className="font-mono" dir="ltr">
                  {c.tailnet_ip}
                </span>
              </span>
              {!c.reachable && <span className="text-xs text-[var(--color-warn)]">{tr("cs_ts_found_blocked")}</span>}
            </span>
            <Button leftIcon={<Plus size={14} aria-hidden />} onClick={() => void addOnTailscale(c.tailnet_ip, c.lan_host, c.tailnet_name).then(onAdded)}>
              {tr("add")}
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}
