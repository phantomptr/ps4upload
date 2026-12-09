import { useEffect, useRef, type ReactNode } from "react";
import { activateFocusTrap, initialFocus } from "../lib/focusTrap";

/** A small modal: a title, its content, Escape or the backdrop closes it. Tab and Shift+Tab stay
 *  inside it (lib/focusTrap), and focus goes back to what had it when it closes. */
export function Dialog({
  title,
  onClose,
  children,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  // The latest onClose, so a parent's re-render doesn't re-run the focus effect.
  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  }, [onClose]);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    if (ref.current) initialFocus(ref.current).focus({ preventScroll: true });
    // Only the topmost dialog acts on Tab and Escape: one opened from inside another closes alone.
    const release = activateFocusTrap(() => ref.current, document, {
      onEscape: () => closeRef.current(),
    });
    return () => {
      release();
      prev?.focus?.({ preventScroll: true });
    };
  }, []);
  return (
    <div
      className="fixed inset-0 z-40 flex items-end justify-center bg-black/50 p-3 sm:items-center"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        className="surface-panel surface-float w-full max-w-md p-5 shadow-[var(--shadow-2)] outline-none"
      >
        <h2 className="mb-3 text-base font-semibold">{title}</h2>
        {children}
      </div>
    </div>
  );
}
