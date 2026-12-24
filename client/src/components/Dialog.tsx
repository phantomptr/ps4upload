import { useEffect, useId, useRef, type ReactNode, type RefObject } from "react";
import { X } from "lucide-react";
import { useTr } from "../state/lang";
import { activateFocusTrap, initialFocus } from "../lib/focusTrap";
import { useScrollLock } from "../lib/useScrollLock";

/** A modal the way PS5Upload's look: a header with its title and a close button, the content
 *  (scrolls when long), and an optional footer row of buttons. Escape, the close button or the
 *  backdrop closes it. Tab and Shift+Tab stay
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
  footer,
  titleIcon,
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
  /** A wide box, for a picture or a video; "form": room for a sheet with a few sections. */
  wide?: boolean | "form";
  /** Buttons along the bottom, under a line. */
  footer?: ReactNode;
  /** An icon before the title. */
  titleIcon?: ReactNode;
}) {
  const tr = useTr();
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
      className="fixed inset-0 z-40 flex items-end justify-center bg-black/50 p-3 pt-[calc(var(--safe-top)+0.75rem)] pb-[calc(var(--safe-bottom)+0.75rem)] sm:items-center"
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
        className={(wide === "form" ? "max-w-2xl " : wide ? "max-w-5xl " : "max-w-md ") + "anim-pop surface-panel surface-float flex max-h-[min(90dvh,calc(100dvh-var(--safe-top)-var(--safe-bottom)-1.5rem))] w-full flex-col overflow-hidden shadow-[var(--shadow-2)] outline-none"}
      >
        <header className="flex items-center justify-between gap-3 border-b border-[var(--color-border)] px-5 py-3.5">
          <h2 id={titleId} className="flex min-w-0 items-center gap-2 text-base font-semibold leading-snug tracking-[-0.01em]">
            {titleIcon}
            <span className="line-clamp-2 min-w-0 break-words">{title}</span>
          </h2>
          {/* A question waits for its answer: no close button there (Escape still says no). */}
          {role !== "alertdialog" && (
            <button
              type="button"
              onClick={onClose}
              aria-label={tr("close")}
              title={tr("close")}
              data-testid="dialog-close"
              className="grid h-9 w-9 shrink-0 place-items-center rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] text-[var(--color-muted)] shadow-[var(--edge-highlight)] hover:text-[var(--color-text)]"
            >
              <X size={16} aria-hidden />
            </button>
          )}
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{children}</div>
        {footer && (
          <footer className="flex flex-wrap items-center justify-end gap-2 border-t border-[var(--color-border)] px-5 py-3.5">
            {footer}
          </footer>
        )}
      </div>
    </div>
  );
}
