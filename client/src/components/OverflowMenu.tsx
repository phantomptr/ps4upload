import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ChevronDown, MoreHorizontal } from "lucide-react";
import { useTr } from "../state/lang";
import { Button, type ButtonSize, type ButtonVariant } from "./Button";
import { MenuList, nextEnabled, type MenuItem } from "./Menu";

/** One action inside an OverflowMenu. */
export type OverflowMenuItem = MenuItem;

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
  /** Beside the label, or in place of the ⋯. */
  triggerIcon?: ReactNode;
  triggerVariant?: ButtonVariant;
  triggerClassName?: string;
}

export { nextEnabled };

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
  const [position, setPosition] = useState<CSSProperties>({});
  const wrapRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuId = useId();

  const close = () => {
    setOpen(false);
    triggerRef.current?.focus();
  };

  // Open upward when there is little room below.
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
        <Button {...triggerProps} leftIcon={triggerIcon ?? <MoreHorizontal size={16} aria-hidden />} />
      )}
      {open && createPortal(
        <MenuList
          items={items}
          onClose={close}
          label={label}
          id={menuId}
          boxRef={menuRef}
          style={position}
          className="surface-panel surface-float anim-pop fixed z-50 flex min-w-48 flex-col overflow-y-auto p-1 shadow-[var(--shadow-2)]"
        />,
        document.body,
      )}
    </div>
  );
}
