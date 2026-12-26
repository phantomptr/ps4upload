import { useEffect } from "react";
import { create } from "zustand";
import { ArrowRightLeft } from "lucide-react";
import { discoverConsoles, type MoveLeft } from "../api/engine";
import { Button } from "../components/Button";
import { Callout } from "../components/Callout";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { findMovedConsole, hostIdOf, moveHostId, rememberHostIds, shouldLook } from "../lib/movedConsole";
import { usePayloadsStore } from "../lib/payloads";
import { moveConsoleSettings, moveEngineStores } from "../state/consoleSettings";
import { useConsolesStore } from "../state/consoles";
import { useOwnConsoles } from "../state/ownConsoles";
import { useConsoleStatusStore } from "../state/consoleStatus";
import { useTr } from "../state/lang";

/** The PS4 on show stopped answering and the same PS4 (by its ID) answers at `to`. Cleared by
 *  Switch, Dismiss, or another PS4 being picked. */
interface MovedState {
  offer: { from: string; to: string } | null;
  /** Switch, or Retry for what stayed behind, is at work. */
  moving: boolean;
  /** Why it did nothing yet: it can be pressed again. */
  error: unknown;
  /** What did not go along to `to`, until it is dismissed. */
  left: MovedLeft | null;
  /** When each address was last looked for, so a PS4 that stays down is looked for at most
   *  every few minutes. */
  lastLookAt: Record<string, number>;
  looking: boolean;
}

interface MovedLeft {
  from: string;
  to: string;
  stores: MoveLeft[];
}

/** For its test too. */
export const useMovedStore = create<MovedState>(() => ({ offer: null, moving: false, error: null, left: null, lastLookAt: {}, looking: false }));

/** The engine's parts in the words of the screens that show them. */
const STORE_KEYS: Record<string, string> = {
  save_backups: "auto_backup_title",
  schedules: "schedules_title",
  remote_play: "remote_play",
  mesh_drives: "drive_title",
  fan: "fan_title",
  cheats: "nav_cheats",
  drive_names: "files_drives",
  queue: "queue_title",
};

/** Moves everything kept for the PS4, then switches to it: its screens read the new address with
 *  everything there already. */
export async function switchTo(from: string, to: string): Promise<void> {
  if (useMovedStore.getState().moving) return;
  useMovedStore.setState({ moving: true, error: null });
  logAction(`console moved: ${from} -> ${to}`);
  let stores: MoveLeft[];
  try {
    stores = await moveConsoleSettings(from, to);
  } catch (error) {
    useMovedStore.setState({ moving: false, error });
    return;
  }
  // Before the ID moves: a mark without one takes it along when it is known by now.
  useOwnConsoles.getState().learnIds();
  moveHostId(from, to);
  useOwnConsoles.getState().move(from, to);
  // The loader ports saved for it go with it.
  usePayloadsStore.getState().movePorts(from, to);
  useConsolesStore.getState().readdress(from, to);
  useMovedStore.setState({ offer: null, moving: false, left: stores.length ? { from, to, stores } : null });
}

/** Asks the engine again for what stayed behind. The app's own settings went with Switch. */
export async function retryLeft(): Promise<void> {
  const { left, moving } = useMovedStore.getState();
  if (!left || moving) return;
  const { from, to } = left;
  useMovedStore.setState({ moving: true, error: null });
  logAction(`console moved: ${from} -> ${to} (again)`);
  try {
    const stores = await moveEngineStores(from, to);
    // Dismissed meanwhile: it stays away.
    const shown = useMovedStore.getState().left === left;
    useMovedStore.setState({ moving: false, ...(shown ? { left: stores.length ? { from, to, stores } : null } : {}) });
  } catch (error) {
    useMovedStore.setState({ moving: false, error });
  }
}

export function MovedConsoleLeftView({
  left,
  moving = false,
  error = null,
  onRetry,
  onDismiss,
}: {
  left: MovedLeft;
  moving?: boolean;
  error?: string | null;
  onRetry: () => void;
  onDismiss: () => void;
}) {
  const tr = useTr();
  // A linked drive has its own way to go on; the rest is set up again.
  const linked = left.stores.filter((s) => s.why === "linked");
  const label = (s: MoveLeft) => tr(STORE_KEYS[s.store] ?? "nav_settings") + (s.name ? ` (${s.name})` : "");
  const what = [...new Set(left.stores.filter((s) => s.why !== "linked").map(label))].join(", ");
  return (
    <Callout
      tone="warn"
      className="mx-3 mt-3 md:mx-5"
      title={tr("moved_console_title", { to: left.to })}
      action={
        <Button size="sm" loading={moving} onClick={onRetry}>
          {tr("retry")}
        </Button>
      }
      onDismiss={onDismiss}
    >
      <span data-testid="moved-console-left">
        {what && <span className="block">{tr("moved_console_left", { what })}</span>}
        {linked.length > 0 && (
          <span className="block">
            {tr("moved_console_linked", { names: linked.map((s) => s.name || tr("drive_title")).join(", "), screen: tr("drive_title"), unlink: tr("drive_unlink"), retry: tr("retry") })}
          </span>
        )}
        {error && <span className="error-text mt-1 block text-[var(--color-bad)]">{error}</span>}
      </span>
    </Callout>
  );
}

export function MovedConsoleBannerView({
  offer,
  selected,
  moving = false,
  error = null,
  onSwitch,
  onDismiss,
}: {
  offer: { from: string; to: string } | null;
  selected: string | null;
  moving?: boolean;
  error?: string | null;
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
            {error && <span className="error-text mt-1 block text-[var(--color-bad)]">{error}</span>}
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap gap-2">
          <Button size="sm" variant="primary" loading={moving} onClick={() => onSwitch(offer.from, offer.to)}>
            {tr("moved_console_switch", { to: offer.to })}
          </Button>
          <Button size="sm" variant="ghost" disabled={moving} onClick={onDismiss}>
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
  const moving = useMovedStore((s) => s.moving);
  const error = useMovedStore((s) => s.error);
  const tr = useTr();
  const left = useMovedStore((s) => s.left);
  if (left && left.to === selected) {
    return (
      <MovedConsoleLeftView
        left={left}
        moving={moving}
        error={error ? errorText(tr, error) : null}
        onRetry={() => void retryLeft()}
        onDismiss={() => useMovedStore.setState({ left: null, error: null })}
      />
    );
  }
  return (
    <MovedConsoleBannerView
      offer={offer}
      selected={selected}
      moving={moving}
      error={error ? errorText(tr, error) : null}
      onSwitch={(from, to) => void switchTo(from, to)}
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
          useMovedStore.setState({ offer: { from: addr, to }, error: null });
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
