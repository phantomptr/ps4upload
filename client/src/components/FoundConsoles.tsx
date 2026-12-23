import { useEffect, useRef } from "react";
import clsx from "clsx";
import { ArrowRightLeft, Loader2, Plus, Search } from "lucide-react";
import type { FoundConsole } from "../api/engine";
import { switchTo, useMovedStore } from "../layout/MovedConsoleBanner";
import { errorText } from "../lib/errorText";
import { savedElsewhere } from "../lib/movedConsole";
import { isPhoneApp } from "../lib/pickedFiles";
import { engineStillStarting, scanForConsoles, soleRunning, useDiscoverStore } from "../state/discover";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { Button } from "./Button";

/** The iPhone or iPad app: there, finding a PS4 needs the Local Network permission. */
function isApplePhoneApp(): boolean {
  return isPhoneApp() && !/Android/i.test(navigator.userAgent);
}

/** "Find PS4s", or "Looking…" while it looks. */
export function FindButton() {
  const tr = useTr();
  const busy = useDiscoverStore((s) => s.busy);
  const error = useDiscoverStore((s) => s.error);
  const looking = busy || engineStillStarting(error);
  return (
    <Button onClick={() => void scanForConsoles()} disabled={looking}>
      {looking ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Search className="h-4 w-4" aria-hidden />}
      {looking ? tr("finding") : tr("find_consoles")}
    </Button>
  );
}

/** The PS4s found on the network, each with one Add. One whose helper runs says so; when it is
 *  the only such one it is picked out, so it takes one press. A saved PS4 that answers at a new
 *  address says that instead: adding it again would leave its name, pairings and settings behind. */
export function FoundConsoles({ onAdd }: { onAdd: (found: FoundConsole) => void }) {
  const tr = useTr();
  const { busy, found, error, blind } = useDiscoverStore();
  const consoles = useConsolesStore((s) => s.consoles);
  const saved = consoles.map((c) => c.addr);
  const oldOf = new Map((found ?? []).map((f) => [f.addr, savedElsewhere(f, found ?? [], saved)]));
  const sole = soleRunning(found?.filter((f) => !oldOf.get(f.addr)) ?? null, saved)?.addr;
  const moving = useMovedStore((s) => s.moving);
  const moveError = useMovedStore((s) => s.error);
  const soleRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    // Ready for Enter or OK, but never taken from a field being typed in.
    if (sole && (!document.activeElement || document.activeElement === document.body)) {
      soleRef.current?.focus({ preventScroll: true });
    }
  }, [sole]);
  const failed = !busy && error !== null && !engineStillStarting(error);
  const none = !busy && !error && found?.length === 0;
  const rows = [...(found ?? [])].sort((a, b) => Number(b.helperRunning ?? false) - Number(a.helperRunning ?? false));
  return (
    <div className="flex flex-col gap-2" aria-busy={busy}>
      {failed && (
        <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
          {errorText(tr, error)}
        </p>
      )}
      {none && (
        <>
          <p className="text-sm">{tr(blind ? "found_none_blind" : "found_none")}</p>
          {isApplePhoneApp() && <p className="text-sm text-[var(--color-muted)]">{tr("found_none_ios")}</p>}
        </>
      )}
      {rows.length > 0 && (
        <ul className="flex flex-col gap-2" data-testid="found-consoles">
          {rows.map((f) => {
            const already = saved.includes(f.addr);
            const old = oldOf.get(f.addr) ?? null;
            const oldName = consoles.find((c) => c.addr === old)?.name || tr("ps4_default_name");
            return (
              <li
                key={f.addr}
                className={clsx(
                  "flex flex-wrap items-center justify-between gap-x-3 gap-y-2 rounded-[var(--radius-field)] bg-[var(--color-surface)] px-3 py-2",
                  f.addr === sole && "ring-1 ring-[var(--color-accent)]",
                )}
              >
                <span className="flex min-w-0 flex-1 basis-40 flex-col gap-1">
                  <span className="min-w-0 truncate text-sm">
                    {f.name ? `${f.name} · ` : ""}
                    <span className="font-mono" dir="ltr">
                      {f.addr}
                    </span>
                  </span>
                  {f.helperRunning === true && (
                    <span className="flex items-baseline gap-1.5 text-xs font-medium text-[var(--color-good)]">
                      <span className="h-1.5 w-1.5 shrink-0 -translate-y-px rounded-full bg-current" aria-hidden />
                      {tr("found_helper_running")}
                    </span>
                  )}
                  {old && <span className="text-xs">{tr("found_new_address", { name: oldName, from: old })}</span>}
                  {f.helperRunning === false && !already && !old && (
                    <span className="text-xs text-[var(--color-muted)]">{tr(f.resting ? "v5_home_rest_mode" : "cs_add_helper_off")}</span>
                  )}
                </span>
                {old ? (
                  <Button variant="primary" loading={moving} leftIcon={<ArrowRightLeft className="h-4 w-4" aria-hidden />} onClick={() => void switchTo(old, f.addr)}>
                    {tr("found_update_address")}
                  </Button>
                ) : (
                <Button
                  ref={f.addr === sole ? soleRef : undefined}
                  variant={already ? "ghost" : f.helperRunning ? "primary" : "secondary"}
                  disabled={already}
                  onClick={() => onAdd(f)}
                >
                  {!already && <Plus className="h-4 w-4" aria-hidden />}
                  {already ? tr("added") : tr("add")}
                </Button>
                )}
                {old && moveError !== null && (
                  <p role="alert" className="error-text basis-full text-sm text-[var(--color-bad)]">
                    {errorText(tr, moveError)}
                  </p>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
