import { useEffect, useRef, useState, type MouseEvent } from "react";
import { Check, X } from "lucide-react";
import { CONSOLE_NAME_MAX } from "../state/consoles";
import { useTr } from "../state/lang";

/**
 * A saved PS4's name, edited in place. Enter or the check saves, Escape or the cross puts the old
 * name back. An empty field saves as the default name ("PS4"), which the field shows while empty
 * (`fallback`: how a list shows a PS4 without a name, when that says more).
 *
 * Leaving the field (a click elsewhere) also cancels: nothing is renamed without the person saying
 * so. The two buttons keep the field focused when pressed, so pressing one is not a leave.
 */
export function ConsoleNameEditor({
  name,
  fallback: listed,
  onSave,
  onCancel,
  className = "",
  testId,
}: {
  name: string;
  fallback?: string;
  onSave: (name: string) => void;
  onCancel: () => void;
  className?: string;
  testId?: string;
}) {
  const tr = useTr();
  const [value, setValue] = useState(name);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const done = useRef(false);
  useEffect(() => {
    const el = inputRef.current;
    if (!el) return;
    el.focus({ preventScroll: true });
    el.select();
  }, []);

  const save = () => {
    if (done.current) return;
    done.current = true;
    onSave(value);
  };
  const cancel = () => {
    if (done.current) return;
    done.current = true;
    onCancel();
  };
  const fallback = listed ?? tr("ps4_default_name");
  // A pressed button keeps focus on the field (WebKit does not focus a pressed button, so a blur
  // would come first and cancel).
  const keepFocus = (e: MouseEvent) => e.preventDefault();

  return (
    <span
      className={`inline-flex select-text items-center gap-1 rounded-full border border-[var(--color-accent)] bg-[var(--color-surface)] py-0.5 ps-1 pe-0.5 ${className}`}
      data-testid={testId}
      onBlur={(e) => {
        if (e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget)) return;
        cancel();
      }}
    >
      <input
        ref={inputRef}
        value={value}
        maxLength={CONSOLE_NAME_MAX}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            save();
          } else if (e.key === "Escape") {
            // Only the field: a dialog around it stays open.
            e.preventDefault();
            e.stopPropagation();
            cancel();
          }
        }}
        placeholder={fallback}
        aria-label={tr("console_rename_field", { name: name || fallback })}
        title={tr("console_rename_empty_hint", { name: fallback })}
        dir="auto"
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        enterKeyHint="done"
        className="w-40 min-w-0 rounded-full bg-transparent px-2 py-1 text-sm font-normal outline-none sm:w-48"
      />
      <button
        type="button"
        onMouseDown={keepFocus}
        onClick={save}
        aria-label={tr("console_rename_save")}
        title={tr("console_rename_save")}
        className="grid h-7 w-7 shrink-0 place-items-center rounded-full text-[var(--color-good)] hover:bg-[var(--color-surface-2)]"
      >
        <Check className="h-4 w-4" aria-hidden />
      </button>
      <button
        type="button"
        onMouseDown={keepFocus}
        onClick={cancel}
        aria-label={tr("cancel")}
        title={tr("cancel")}
        className="grid h-7 w-7 shrink-0 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-2)]"
      >
        <X className="h-4 w-4" aria-hidden />
      </button>
    </span>
  );
}
