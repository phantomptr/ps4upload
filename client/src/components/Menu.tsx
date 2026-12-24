import clsx from "clsx";
import { useEffect, useRef, type CSSProperties, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { useBackDismiss } from "../lib/systemBack";
import { Spinner } from "./Spinner";

/** One action of a menu. */
export interface MenuItem {
  label: string;
  /** A 12-14 px icon before the label. */
  icon?: ReactNode;
  onSelect: () => void;
  disabled?: boolean;
  /** Shows a spinner and disables the item while its action runs. */
  loading?: boolean;
  /** A delete or other change that can't be undone: shown in red. */
  destructive?: boolean;
  /** Tooltip: why, not what (the label says what). */
  title?: string;
  /** A short second line saying what the item does. */
  description?: string;
  testId?: string;
  /** A line before this item. */
  separator?: boolean;
}

/** The next enabled item from `from` going `step` (wrapping), or -1 when none is. */
export function nextEnabled(items: readonly Pick<MenuItem, "disabled" | "loading">[], from: number, step: 1 | -1): number {
  const n = items.length;
  for (let k = 1; k <= n; k++) {
    const i = (((from + k * step) % n) + n) % n;
    if (!items[i].disabled && !items[i].loading) return i;
  }
  return -1;
}

/**
 * The list of a menu, in a box its owner places (OverflowMenu, a console's row): it starts on the
 * first item that can be used, the arrow keys move through them, Home and End jump, and Escape, Tab,
 * Android's Back or a choice closes it. `onClose` puts the focus back where the menu was opened.
 */
export function MenuList({
  items,
  onClose,
  label,
  id,
  boxRef,
  className = "",
  style,
  testId,
}: {
  items: MenuItem[];
  onClose: () => void;
  label: string;
  id?: string;
  boxRef?: RefObject<HTMLDivElement | null>;
  className?: string;
  style?: CSSProperties;
  testId?: string;
}) {
  const own = useRef<HTMLDivElement | null>(null);
  const ref = boxRef ?? own;
  // Android's Back closes the menu first.
  useBackDismiss(true, onClose);
  const focusItem = (i: number) => {
    ref.current?.querySelectorAll<HTMLElement>('[role="menuitem"]')[i]?.focus();
  };
  // Once its owner has put it in place: something hidden takes no focus.
  useEffect(() => {
    const first = nextEnabled(items, -1, 1);
    if (first >= 0) focusItem(first);
    // Once per opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const onKeyDown = (e: KeyboardEvent) => {
    const at = Array.from(ref.current?.querySelectorAll('[role="menuitem"]') ?? []).indexOf(document.activeElement as Element);
    let next: number;
    if (e.key === "ArrowDown") next = nextEnabled(items, at, 1);
    else if (e.key === "ArrowUp") next = nextEnabled(items, at < 0 ? items.length : at, -1);
    else if (e.key === "Home") next = nextEnabled(items, -1, 1);
    else if (e.key === "End") next = nextEnabled(items, items.length, -1);
    else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
      return;
    } else if (e.key === "Tab") {
      // Tab goes on from what the menu hangs from. Closing alone removed the focused item, and the
      // browser then started again from the top of the page.
      onClose();
      return;
    } else return;
    e.preventDefault();
    if (next >= 0) focusItem(next);
  };

  return (
    <div
      ref={ref}
      id={id}
      role="menu"
      aria-label={label}
      data-own-arrows
      data-testid={testId}
      onKeyDown={onKeyDown}
      style={style}
      className={className}
    >
      {items.map((item, i) => (
        <div key={`${item.label}-${i}`} role="none">
          {item.separator && i > 0 && <div role="separator" className="my-1 border-t border-[var(--color-border)]" />}
          <button
            type="button"
            role="menuitem"
            tabIndex={-1}
            disabled={item.disabled || item.loading}
            title={item.title}
            data-testid={item.testId}
            onClick={() => {
              onClose();
              item.onSelect();
            }}
            className={clsx(
              "flex w-full items-start gap-2 rounded-[var(--radius-field)] px-3 py-2 text-start text-sm hover:bg-[var(--color-surface-2)] focus:bg-[var(--color-surface-2)] disabled:cursor-not-allowed disabled:opacity-50",
              item.destructive ? "text-[var(--color-bad)]" : "text-[var(--color-text)]",
            )}
          >
            <span className="mt-0.5 shrink-0 empty:hidden">{item.loading ? <Spinner size={14} tone="inherit" /> : item.icon}</span>
            <span className="min-w-0">
              <span className="block">{item.label}</span>
              {item.description && <span className="block max-w-sm text-xs text-[var(--color-muted)]">{item.description}</span>}
            </span>
          </button>
        </div>
      ))}
    </div>
  );
}
