import clsx from "clsx";
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { useBackDismiss } from "../lib/systemBack";
import { createPortal } from "react-dom";
import { ChevronDown, MoreHorizontal } from "lucide-react";
import { useTr } from "../state/lang";
import { Button, type ButtonSize, type ButtonVariant } from "./Button";
import { Spinner } from "./Spinner";

/** One action inside an OverflowMenu. */
export interface OverflowMenuItem {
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

export interface OverflowMenuProps {
  items: OverflowMenuItem[];
  /** The trigger's name for screen readers; "More actions" by default. */
  ariaLabel?: string;
  buttonTitle?: string;
  /** Which edge of the trigger the menu lines up with. */
  align?: "left" | "right";
  size?: ButtonSize;
  /** A labelled trigger ("Add ▾") instead of the bare ⋯, for when the menu is the main way in. */
  triggerLabel?: string;
  triggerIcon?: ReactNode;
  triggerVariant?: ButtonVariant;
  triggerClassName?: string;
}

/** The next enabled item from `from` going `step` (wrapping), or -1 when none is. */
export function nextEnabled(items: readonly Pick<OverflowMenuItem, "disabled" | "loading">[], from: number, step: 1 | -1): number {
  const n = items.length;
  for (let k = 1; k <= n; k++) {
    const i = (((from + k * step) % n) + n) % n;
    if (!items[i].disabled && !items[i].loading) return i;
  }
  return -1;
}

/**
 * A "More actions" button (⋯) with a small menu of the less common actions, so a row shows one
 * main button and not seven. Arrow keys move through the items, Home and End jump, Escape or a
 * click outside closes it, and focus goes back to the trigger. The menu opens upward when the
 * trigger sits near the bottom of the window. It is rendered outside the list so a scrolling
 * panel cannot clip it or leave it behind a status message.
 */
export function OverflowMenu({
  items,
  ariaLabel,
  buttonTitle,
  align = "right",
  size = "sm",
  triggerLabel,
  triggerIcon,
  triggerVariant = "ghost",
  triggerClassName,
}: OverflowMenuProps) {
  const tr = useTr();
  const label = ariaLabel ?? tr("more_actions");
  const [open, setOpen] = useState(false);
  // Android's Back closes the menu first.
  useBackDismiss(open, () => setOpen(false));
  const [position, setPosition] = useState<CSSProperties>({});
  const wrapRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuId = useId();

  const close = (toTrigger: boolean) => {
    setOpen(false);
    if (toTrigger) triggerRef.current?.focus();
  };

  const focusItem = (i: number) => {
    menuRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]')[i]?.focus();
  };

  // Open upward when there is little room below, and start on the first enabled item.
  useLayoutEffect(() => {
    if (!open) return;
    const rect = triggerRef.current?.getBoundingClientRect();
    if (rect) {
      const below = window.innerHeight - rect.bottom;
      const up = below < 220 && rect.top > below;
      const width = menuRef.current?.getBoundingClientRect().width ?? 192;
      const left = align === "right" ? rect.right - width : rect.left;
      setPosition({
        left: Math.max(8, Math.min(left, window.innerWidth - width - 8)),
        ...(up ? { bottom: window.innerHeight - rect.top + 4 } : { top: rect.bottom + 4 }),
        maxHeight: Math.max(48, Math.min(320, (up ? rect.top : below) - 12)),
        maxWidth: "calc(100vw - 16px)",
      });
    }
    const first = nextEnabled(items, -1, 1);
    if (first >= 0) focusItem(first);
    // Measured once per opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onPointer = (e: Event) => {
      if (!wrapRef.current?.contains(e.target as Node) && !menuRef.current?.contains(e.target as Node)) setOpen(false);
    };
    // A scroll that brought the trigger into view arrives a frame after the menu opened: only a
    // scroll after the menu has settled closes it.
    const openedAt = performance.now();
    const onScroll = (e: Event) => {
      if (performance.now() - openedAt < 250) return;
      if (!menuRef.current?.contains(e.target as Node)) setOpen(false);
    };
    const onResize = () => setOpen(false);
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onResize);
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onResize);
    };
  }, [open]);

  if (items.length === 0) return null;

  const onMenuKey = (e: KeyboardEvent) => {
    const at = Array.from(menuRef.current?.querySelectorAll('[role="menuitem"]') ?? []).indexOf(
      document.activeElement as Element,
    );
    let next: number;
    if (e.key === "ArrowDown") next = nextEnabled(items, at, 1);
    else if (e.key === "ArrowUp") next = nextEnabled(items, at < 0 ? items.length : at, -1);
    else if (e.key === "Home") next = nextEnabled(items, -1, 1);
    else if (e.key === "End") next = nextEnabled(items, items.length, -1);
    else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close(true);
      return;
    } else if (e.key === "Tab") {
      // Tab goes on from the menu's button. Closing alone removed the focused item, and the
      // browser then started again from the top of the page.
      close(true);
      return;
    } else return;
    e.preventDefault();
    if (next >= 0) focusItem(next);
  };

  const triggerProps = {
    ref: triggerRef,
    variant: triggerVariant,
    size,
    onClick: () => setOpen((v) => !v),
    "aria-haspopup": "menu" as const,
    "aria-expanded": open,
    "aria-controls": open ? menuId : undefined,
    "aria-label": label,
    title: buttonTitle ?? label,
    className: triggerClassName,
  };

  return (
    <div ref={wrapRef} className="relative inline-block">
      {triggerLabel ? (
        <Button {...triggerProps} leftIcon={triggerIcon} rightIcon={<ChevronDown size={14} aria-hidden />}>
          {triggerLabel}
        </Button>
      ) : (
        <Button {...triggerProps} leftIcon={<MoreHorizontal size={16} aria-hidden />} />
      )}
      {open && createPortal(
        <div
          ref={menuRef}
          id={menuId}
          role="menu"
          aria-label={label}
          data-own-arrows
          onKeyDown={onMenuKey}
          style={position}
          className="surface-panel surface-float anim-pop fixed z-50 flex min-w-48 flex-col overflow-y-auto p-1 shadow-[var(--shadow-2)]"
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
                  close(true);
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
                  {item.description && (
                    <span className="block text-xs text-[var(--color-muted)]">{item.description}</span>
                  )}
                </span>
              </button>
            </div>
          ))}
        </div>,
        document.body,
      )}
    </div>
  );
}
