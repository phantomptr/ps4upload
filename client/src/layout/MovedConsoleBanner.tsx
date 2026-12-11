import { useEffect } from "react";
import { create } from "zustand";
import { ArrowRightLeft } from "lucide-react";
import { discoverConsoles } from "../api/engine";
import { Button } from "../components/Button";
import { logAction } from "../lib/appLog";
import { findMovedConsole, hostIdOf, moveHostId, rememberHostIds, shouldLook } from "../lib/movedConsole";
import { usePayloadsStore } from "../lib/payloads";
import { moveConsoleSettings } from "../state/consoleSettings";
import { useConsolesStore } from "../state/consoles";
import { useConsoleStatusStore } from "../state/consoleStatus";
import { useTr } from "../state/lang";

/** The PS4 on show stopped answering and the same PS4 (by its ID) answers at `to`. Cleared by
 *  Switch, Dismiss, or another PS4 being picked. */
interface MovedState {
  offer: { from: string; to: string } | null;
  /** When each address was last looked for, so a PS4 that stays down is looked for at most
   *  every few minutes. */
  lastLookAt: Record<string, number>;
  looking: boolean;
}

const useMovedStore = create<MovedState>(() => ({ offer: null, lastLookAt: {}, looking: false }));

export function MovedConsoleBannerView({
  offer,
  selected,
  onSwitch,
  onDismiss,
}: {
  offer: { from: string; to: string } | null;
  selected: string | null;
  onSwitch: (from: string, to: string) => void;
  onDismiss: () => void;
}) {
  const tr = useTr();
  if (!offer || offer.from !== selected) return null;
  return (
    <div
      role="status"
      data-testid="moved-console"
      className="mx-3 mt-3 rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-accent)_35%,transparent)] bg-[var(--color-accent-soft)] px-4 py-2.5 text-[var(--color-text)] md:mx-5"
    >
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:gap-3">
        <div className="flex min-w-0 flex-1 items-start gap-3">
          <ArrowRightLeft size={18} className="mt-0.5 shrink-0 text-[var(--color-accent)]" aria-hidden />
          <p className="text-sm">
            <span className="font-medium">{tr("moved_console_title", { to: offer.to })}</span>{" "}
            {tr("moved_console_body", { from: offer.from })}
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap gap-2">
          <Button size="sm" variant="primary" onClick={() => onSwitch(offer.from, offer.to)}>
            {tr("moved_console_switch", { to: offer.to })}
          </Button>
          <Button size="sm" variant="ghost" onClick={onDismiss}>
            {tr("moved_console_dismiss")}
          </Button>
        </div>
      </div>
    </div>
  );
}

/** "Your PS4 now answers at …: Switch / Dismiss", for the PS4 on show. */
export function MovedConsoleBanner() {
  const selected = useConsolesStore((s) => s.selected);
  const offer = useMovedStore((s) => s.offer);
  return (
    <MovedConsoleBannerView
      offer={offer}
      selected={selected}
      onSwitch={(from, to) => {
        logAction(`console moved: ${from} -> ${to}`);
        useMovedStore.setState({ offer: null });
        moveHostId(from, to);
        moveConsoleSettings(from, to);
        // The loader port saved for it goes with it.
        const payloads = usePayloadsStore.getState();
        if (payloads.ports[from]) payloads.setPort(to, payloads.ports[from]);
        useConsolesStore.getState().readdress(from, to);
      }}
      onDismiss={() => useMovedStore.setState({ offer: null })}
    />
  );
}

/** How often a PS4 that is down is checked against shouldLook's wait. */
const TICK_MS = 60_000;

/** While the PS4 on show does not answer, look on the network for the same PS4 at another
 *  address. Mounted once, in the shell. */
export function useMovedConsoleWatch(): void {
  const addr = useConsolesStore((s) => s.selected);
  const light = useConsoleStatusStore((s) => (addr ? s.byAddr[addr]?.light : undefined));
  useEffect(() => {
    if (!addr || light !== "down" || !hostIdOf(addr)) return;
    const look = async () => {
      const st = useMovedStore.getState();
      if (st.looking || !shouldLook(light, st.lastLookAt[addr], Date.now())) return;
      useMovedStore.setState({ looking: true, lastLookAt: { ...st.lastLookAt, [addr]: Date.now() } });
      try {
        const saved = useConsolesStore.getState().consoles.map((c) => c.addr);
        const found = await discoverConsoles({ quiet: true });
        const to = findMovedConsole(addr, hostIdOf(addr), found, saved);
        rememberHostIds(found, saved);
        // Still the PS4 on show, and still not answering.
        const stillDown = useConsoleStatusStore.getState().byAddr[addr]?.light === "down";
        if (to && useConsolesStore.getState().selected === addr && stillDown) {
          useMovedStore.setState({ offer: { from: addr, to } });
        }
      } catch {
        // No answer from the network look: try again later.
      } finally {
        useMovedStore.setState({ looking: false });
      }
    };
    void look();
    const id = window.setInterval(() => void look(), TICK_MS);
    return () => window.clearInterval(id);
  }, [addr, light]);
}
