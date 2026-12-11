import clsx from "clsx";
import { Pin, PinOff } from "lucide-react";
import { Button } from "../Button";
import { NAV_ITEMS } from "../../layout/navItems";
import { MAX_PINNED, isArrangeable, toggleHidden, togglePin } from "../../layout/navPrefs";
import { useTr } from "../../state/lang";
import { useSettings } from "../../state/settings";

/** Settings › Sidebar: pin screens to the top, hide the ones not needed. */
export function SidebarSettings() {
  const tr = useTr();
  const hidden = useSettings((s) => s.hiddenNav);
  const pinned = useSettings((s) => s.pinnedNav);
  const set = useSettings((s) => s.set);
  const items = NAV_ITEMS.filter((i) => isArrangeable(i.to));
  const full = pinned.length >= MAX_PINNED;
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="min-w-0 flex-1 text-xs text-[var(--color-muted)]">{tr("sidebar_hint", { n: MAX_PINNED })}</p>
        {(hidden.length > 0 || pinned.length > 0) && (
          <Button size="sm" variant="ghost" onClick={() => set({ hiddenNav: [], pinnedNav: [] })}>
            {tr("sidebar_reset")}
          </Button>
        )}
      </div>
      <ul className="mt-3 grid gap-1 sm:grid-cols-2" data-testid="sidebar-settings">
        {items.map((item) => {
          const Icon = item.icon;
          const name = tr(item.key);
          const isPinned = pinned.includes(item.to);
          const isHidden = hidden.includes(item.to);
          return (
            <li
              key={item.to}
              className="flex items-center gap-2 rounded-[var(--radius-field)] px-2 py-1 hover:bg-[var(--color-surface)]"
            >
              <label className="flex min-w-0 flex-1 items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  className="h-4 w-4 shrink-0 accent-[var(--color-accent)]"
                  checked={!isHidden}
                  aria-label={tr("sidebar_show", { name })}
                  onChange={() => {
                    const next = toggleHidden(hidden, pinned, item.to);
                    set({ hiddenNav: next.hidden, pinnedNav: next.pinned });
                  }}
                />
                <Icon className="h-4 w-4 shrink-0 text-[var(--color-muted)]" aria-hidden />
                <span className={clsx("truncate", isHidden && "text-[var(--color-muted)] line-through")}>{name}</span>
              </label>
              <button
                type="button"
                disabled={isHidden || (!isPinned && full)}
                aria-pressed={isPinned}
                aria-label={tr(isPinned ? "sidebar_unpin" : "sidebar_pin", { name })}
                title={tr(isPinned ? "sidebar_unpin" : "sidebar_pin", { name })}
                onClick={() => set({ pinnedNav: togglePin(pinned, item.to) })}
                className={clsx(
                  "rounded-full p-1.5 disabled:opacity-30",
                  isPinned ? "text-[var(--color-accent-bright)]" : "text-[var(--color-muted)] hover:text-[var(--color-text)]",
                )}
              >
                {isPinned ? <PinOff className="h-4 w-4" aria-hidden /> : <Pin className="h-4 w-4" aria-hidden />}
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}
