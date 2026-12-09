import { ChevronDown, Gamepad2 } from "lucide-react";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";

/** A light chip in the sidebar's header that switches the PS4 the screens show; only there when
 *  more than one PS4 is saved (Connection manages them). */
export function ConsoleSwitcher() {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const select = useConsolesStore((s) => s.select);
  if (consoles.length < 2) return null;
  return (
    <div className="px-5 pb-2">
      <label className="relative flex min-h-8 items-center gap-2 rounded-full border border-[var(--color-border)] bg-[var(--color-surface)] ps-3 pe-2 text-xs hover:border-[var(--color-accent)]">
        <Gamepad2 className="h-3.5 w-3.5 shrink-0 text-[var(--color-muted)]" aria-hidden />
        <span className="sr-only">{tr("console_switch")}</span>
        <select
          value={selected ?? ""}
          onChange={(e) => select(e.target.value)}
          title={tr("console_switch")}
          data-testid="console-switcher"
          className="min-w-0 flex-1 cursor-pointer appearance-none truncate bg-transparent py-1 pe-5 outline-none"
          dir="auto"
        >
          {consoles.map((c) => (
            <option key={c.addr} value={c.addr}>
              {c.name ? `${c.name} · ${c.addr}` : `${tr("ps4_default_name")} · ${c.addr}`}
            </option>
          ))}
        </select>
        <ChevronDown className="pointer-events-none absolute end-2 h-3.5 w-3.5 text-[var(--color-muted)]" aria-hidden />
      </label>
    </div>
  );
}
