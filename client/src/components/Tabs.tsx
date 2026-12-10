import clsx from "clsx";
import { useId, type KeyboardEvent } from "react";
import type { LucideIcon } from "lucide-react";
import { Badge } from "./Badge";

export interface Tab {
  id: string;
  label: string;
  icon?: LucideIcon;
  /** A count or short word after the label. */
  badge?: string | number;
  disabled?: boolean;
}

export interface TabsProps {
  tabs: Tab[];
  value: string;
  onChange: (id: string) => void;
  /** Names the strip for screen readers ("Settings sections"). */
  ariaLabel?: string;
  /** Tab ids are `${idPrefix}-tab-${tab.id}`, so the panel can say which tab labels it
   *  (`aria-labelledby`). A generated prefix when not given. */
  idPrefix?: string;
  /** The id of the panel the tabs control (the caller renders it with role="tabpanel"). */
  panelId?: string;
  size?: "sm" | "md";
  /** A column (Settings' rail on a computer): Up and Down move too. */
  vertical?: boolean;
  className?: string;
}

/** Where Left, Right, Home and End go in a row of `count` items from `current` (wrapping, and
 *  over the ones `isDisabled` says are off); -1 for any other key. */
export function rovingIndex(
  key: string,
  current: number,
  count: number,
  isDisabled: (i: number) => boolean = () => false,
): number {
  if (count <= 0) return -1;
  let step: number;
  let at: number;
  if (key === "ArrowRight") [at, step] = [current + 1, 1];
  else if (key === "ArrowLeft") [at, step] = [current - 1, -1];
  else if (key === "Home") [at, step] = [0, 1];
  else if (key === "End") [at, step] = [count - 1, -1];
  else return -1;
  for (let n = 0; n < count; n++) {
    const i = (((at + n * step) % count) + count) % count;
    if (!isDisabled(i)) return i;
  }
  return -1;
}

/** A row's Left and Right by which way the page is read: the first tab is at the right on a page
 *  read from right to left, so Left goes on there. */
export function readingKey(key: string, rtl = typeof document !== "undefined" && document.documentElement.dir === "rtl"): string {
  if (!rtl) return key;
  return key === "ArrowLeft" ? "ArrowRight" : key === "ArrowRight" ? "ArrowLeft" : key;
}

/** The id `Tabs` gives a tab, for the panel's `aria-labelledby`. */
export function tabId(prefix: string, id: string): string {
  return `${prefix}-tab-${id}`;
}

/**
 * A row of tabs (WAI-ARIA Tabs): Left and Right move between them, Home and End jump to the ends,
 * and only the chosen one is in the Tab order. Use it for sections of one screen (Settings: This
 * app / This PS4). For a view switch inside a card (list or grid) use SegmentedControl.
 */
export function Tabs({ tabs, value, onChange, ariaLabel, idPrefix, panelId, size = "md", vertical, className }: TabsProps) {
  const generated = useId();
  const prefix = idPrefix ?? generated;
  const current = Math.max(
    0,
    tabs.findIndex((t) => t.id === value),
  );
  const onKeyDown = (e: KeyboardEvent) => {
    const arrows: Record<string, string> = { ArrowDown: "ArrowRight", ArrowUp: "ArrowLeft" };
    const key = vertical ? (arrows[e.key] ?? e.key) : readingKey(e.key);
    const next = rovingIndex(key, current, tabs.length, (i) => !!tabs[i].disabled);
    if (next < 0) return;
    e.preventDefault();
    onChange(tabs[next].id);
    document.getElementById(tabId(prefix, tabs[next].id))?.focus();
  };
  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      aria-orientation={vertical ? "vertical" : undefined}
      onKeyDown={onKeyDown}
      className={clsx("flex flex-wrap", vertical ? "gap-1" : "gap-2", className)}
    >
      {tabs.map((tab) => {
        const active = tab.id === value;
        const Icon = tab.icon;
        return (
          <button
            key={tab.id}
            id={tabId(prefix, tab.id)}
            type="button"
            role="tab"
            aria-selected={active}
            aria-controls={panelId}
            tabIndex={active ? 0 : -1}
            disabled={tab.disabled}
            onClick={() => onChange(tab.id)}
            className={clsx(
              "disabled:cursor-not-allowed disabled:opacity-50",
              vertical
                ? clsx(
                    "inline-flex items-center gap-1.5 rounded-[var(--radius-control)] px-3 py-1.5 text-sm font-medium transition-colors",
                    active ? "bg-[var(--color-surface-3)] text-[var(--color-text)]" : "text-[var(--color-muted)] hover:bg-[var(--color-surface-2)]",
                  )
                : size === "md"
                  ? "chip min-h-9 gap-1.5 px-4 text-sm max-md:min-h-11"
                  : "chip min-h-8 gap-1 px-3 text-xs",
            )}
          >
            {Icon && <Icon size={size === "md" ? 14 : 12} aria-hidden="true" />}
            {tab.label}
            {tab.badge !== undefined && <Badge size="sm">{tab.badge}</Badge>}
          </button>
        );
      })}
    </div>
  );
}
