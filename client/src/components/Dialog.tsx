import { useEffect, useId, useRef, type ReactNode, type RefObject } from "react";
import { activateFocusTrap, initialFocus } from "../lib/focusTrap";
import { useScrollLock } from "../lib/useScrollLock";

/** A small modal: a title, its content, Escape or the backdrop closes it. Tab and Shift+Tab stay
 *  inside it (lib/focusTrap), the page behind it doesn't scroll (lib/useScrollLock), and focus
 *  goes back to what had it when it closes. Screen readers read the title as its name. For a
 *  yes/no question use useConfirm() (components/ConfirmDialog) instead of building one here. */
export function Dialog({
  title,
  onClose,
  children,
  role = "dialog",
  describedBy,
  initialFocusRef,
  wide = false,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  /** alertdialog for a question that needs an answer before going on (a confirm). */
  role?: "dialog" | "alertdialog";
  /** The id of the text that says what the dialog is about, read after the title. */
  describedBy?: string;
  /** What gets focus when it opens; the first control by default. */
  initialFocusRef?: RefObject<HTMLElement | null>;
  /** A wide box, for a picture or a video. */
  wide?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useScrollLock(true);
  // The latest onClose, so a parent's re-render doesn't re-run the focus effect.
  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  }, [onClose]);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    const start = initialFocusRef?.current ?? (ref.current ? initialFocus(ref.current) : null);
    start?.focus({ preventScroll: true });
    // Only the topmost dialog acts on Tab and Escape: one opened from inside another closes alone.
    const release = activateFocusTrap(() => ref.current, document, {
      onEscape: () => closeRef.current(),
    });
    return () => {
      release();
      prev?.focus?.({ preventScroll: true });
    };
    // Once per opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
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
        role={role}
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={describedBy}
        tabIndex={-1}
        className={(wide ? "max-w-5xl " : "max-w-md ") + "surface-panel surface-float max-h-[calc(100dvh-1.5rem)] w-full overflow-y-auto p-5 shadow-[var(--shadow-2)] outline-none"}
      >
        <h2 id={titleId} className="mb-3 text-base font-semibold">
          {title}
        </h2>
        {children}
      </div>
    </div>
  );
}
