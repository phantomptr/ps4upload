import { useEffect, useState } from "react";
import { create } from "zustand";
import { WifiOff } from "lucide-react";

import { Button } from "../components/Button";
import { fetchLinkHistory, hintToShow, type LinkHint, type LinkHistory } from "../lib/linkHistory";
import { useDocumentVisible } from "../lib/visibility";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { useSelectedAddr } from "../state/selectedConsole";

/** The episode each PS4's hint was dismissed for (its first drop), this app session. A new
 *  episode shows the hint again. */
const useDismissedStore = create<{ since: Record<string, number> }>(() => ({ since: {} }));

/** How often the engine's record is read while the window shows. The engine answers from memory;
 *  nothing is sent to the PS4. */
const REFRESH_MS = 30_000;

export interface LinkDropBannerViewProps {
  hint: LinkHint | null;
  /** The PS4's own link, when known: the advice for a cable differs. */
  link: LinkHistory["link"];
  onDismiss: () => void;
}

export function LinkDropBannerView({ hint, link, onDismiss }: LinkDropBannerViewProps) {
  const tr = useTr();
  if (!hint) return null;
  const usb = hint.kind === "usb_wifi";
  const title = usb ? tr("link_drops_usb_title") : tr("link_drops_title");
  const body = usb ? tr("link_drops_usb_body") : link?.kind === "wired" ? tr("link_drops_body_wired") : tr("link_drops_body");
  return (
    <div
      role="status"
      data-testid="link-drops"
      className="mx-3 mt-3 rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-warn)_35%,transparent)] bg-[var(--color-warn-soft)] px-4 py-2.5 text-[var(--color-text)] md:mx-5"
    >
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:gap-3">
        <div className="flex min-w-0 flex-1 items-start gap-3">
          <WifiOff size={18} className="mt-0.5 shrink-0 text-[var(--color-warn)]" aria-hidden />
          <p className="text-sm">
            <span className="font-medium">{title}</span> {body}
          </p>
        </div>
        <div className="flex shrink-0 gap-2">
          <Button size="sm" variant="ghost" onClick={onDismiss}>
            {tr("dismiss")}
          </Button>
        </div>
      </div>
    </div>
  );
}

/** The PS4 on show's "keeps dropping" hint, from the engine's record (engine link_drops.rs).
 *  Shown only when the engine says the evidence fits; dismissed per episode. */
export function LinkDropBanner() {
  const addr = useSelectedAddr() ?? "";
  const { light, status } = useConsoleRuntime(addr);
  const dismissed = useDismissedStore((s) => (addr ? s.since[addr] : undefined));
  const visible = useDocumentVisible();
  const [history, setHistory] = useState<{ addr: string; h: LinkHistory } | null>(null);

  useEffect(() => {
    if (!visible || !addr) return;
    let cancelled = false;
    const read = () => {
      fetchLinkHistory(addr)
        .then((h) => {
          if (!cancelled) setHistory({ addr, h });
        })
        // An engine that is down or older has no record: show nothing.
        .catch(() => {
          if (!cancelled) setHistory(null);
        });
    };
    read();
    const id = window.setInterval(read, REFRESH_MS);
    return () => {
      cancelled = true;
      window.clearInterval(id);
    };
    // `light` reads again at once when the PS4 goes down or comes back.
  }, [addr, visible, light]);

  const current = history && history.addr === addr ? history.h : null;
  const hint = hintToShow(current, { dismissedSince: dismissed, resting: status?.resting === true });
  return (
    <LinkDropBannerView
      hint={hint}
      link={current?.link ?? null}
      onDismiss={() => {
        if (!addr || !hint) return;
        useDismissedStore.setState((s) => ({ since: { ...s.since, [addr]: hint.since_ms } }));
      }}
    />
  );
}
