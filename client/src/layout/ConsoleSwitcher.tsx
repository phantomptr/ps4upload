import { useEffect, useId, useRef, useState } from "react";
import { useBackDismiss } from "../lib/systemBack";
import { useNavigate } from "react-router";
import { Cable, Check, ChevronDown, ListOrdered, Plus } from "lucide-react";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { lightColor, lightKey, useConsoleRuntime } from "../state/consoleStatus";

/** A PS4's light and address on one line: "● 192.168.1.50" (the light in words for a screen reader). */
function PathLine({ addr }: { addr: string }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(addr);
  return (
    <span className="flex min-w-0 items-center gap-1.5 text-xs text-[var(--color-muted)]">
      <span aria-hidden className="inline-block h-2 w-2 shrink-0 rounded-full" style={{ background: lightColor(light) }} />
      <span className="truncate" dir="ltr">
        {addr}
      </span>
      <span className="sr-only">{tr(lightKey(light))}</span>
    </span>
  );
}

/**
 * The PS4 on show, as a card under the sidebar's brand (and at the top of More on a phone): its
 * name and firmware, its light and address. It opens a menu to switch to another saved PS4, add
 * one or manage them on Connection.
 */
export function ConsoleSwitcher({ className = "mx-4 mb-1" }: { className?: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const select = useConsolesStore((s) => s.select);
  const active = consoles.find((c) => c.addr === selected) ?? null;
  const rt = useConsoleRuntime(active?.addr);
  const [open, setOpen] = useState(false);
  // Android's Back closes the list first.
  useBackDismiss(open, () => setOpen(false));
  const wrapper = useRef<HTMLDivElement | null>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  const menuId = useId();

  useEffect(() => {
    if (!open) return;
    const outside = (e: Event) => {
      if (e.target instanceof Node && wrapper.current?.contains(e.target)) return;
      setOpen(false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        trigger.current?.focus();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", key);
    };
  }, [open]);

  const go = (to: string) => {
    setOpen(false);
    navigate(to);
  };
  const fw = rt.status?.firmware;
  const item = "flex w-full items-center gap-2 px-4 py-2 text-start text-xs hover:bg-[var(--color-surface-3)]";

  return (
    <div
      className={`relative ${className}`}
      ref={wrapper}
      // Tab past the last choice closes the list.
      onBlur={(e) => {
        if (open && e.relatedTarget instanceof Node && !e.currentTarget.contains(e.relatedTarget)) setOpen(false);
      }}
    >
      <button
        ref={trigger}
        type="button"
        onClick={() => (active ? setOpen((v) => !v) : navigate("/connection"))}
        aria-haspopup={active ? "menu" : undefined}
        aria-expanded={active ? open : undefined}
        aria-controls={open ? menuId : undefined}
        data-testid="console-switcher"
        className="flex min-h-12 w-full items-center gap-2.5 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] py-1.5 ps-1.5 pe-4 text-start text-xs shadow-[var(--edge-highlight),var(--shadow-1)] transition-colors hover:bg-[var(--color-float)]"
      >
        <span className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]">
          <Cable size={15} aria-hidden />
        </span>
        <span className="min-w-0 flex-1 leading-tight">
          {active ? (
            <>
              <span dir="auto" className="block truncate font-medium text-[var(--color-text)]">
                {active.name || tr("ps4_default_name")}
                {fw && <span className="font-normal text-[var(--color-muted)]">{` · ${tr("status_fw", { version: fw })}`}</span>}
              </span>
              <PathLine addr={active.addr} />
            </>
          ) : (
            <span className="text-[var(--color-muted)]">{tr("console_card_none")}</span>
          )}
        </span>
        {active && (
          <ChevronDown size={12} aria-hidden className={`shrink-0 text-[var(--color-muted)] transition-transform ${open ? "rotate-180" : ""}`} />
        )}
      </button>
      {open && (
        <div
          id={menuId}
          role="menu"
          className="glass-float elev-2 absolute inset-x-0 top-[calc(100%+0.35rem)] z-40 overflow-y-auto rounded-[var(--radius-card)] py-1.5"
        >
          {consoles.length > 1 && (
            <ul className="max-h-48 overflow-y-auto" role="none">
              {consoles.map((c) => (
                <li key={c.addr} role="none">
                  <button
                    type="button"
                    role="menuitemradio"
                    aria-checked={c.addr === selected}
                    onClick={() => {
                      select(c.addr);
                      setOpen(false);
                    }}
                    className={`${item} ${c.addr === selected ? "bg-[var(--color-surface-3)]" : ""}`}
                  >
                    {c.addr === selected ? (
                      <Check size={11} className="shrink-0 text-[var(--color-good)]" aria-hidden />
                    ) : (
                      <span className="w-[11px] shrink-0" />
                    )}
                    <span className="min-w-0 flex-1">
                      <span className="block truncate" dir="auto">
                        {c.name || tr("ps4_default_name")}
                      </span>
                      <PathLine addr={c.addr} />
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
          <button type="button" role="menuitem" onClick={() => go("/connection?add=1")} className={`${item} border-t border-[var(--color-border)]`}>
            <Plus size={11} aria-hidden />
            {tr("console_card_add")}
          </button>
          <button type="button" role="menuitem" onClick={() => go("/connection")} className={item}>
            <ListOrdered size={11} aria-hidden />
            {tr("console_card_manage")}
          </button>
        </div>
      )}
    </div>
  );
}
