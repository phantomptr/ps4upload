import { useEffect, useRef, useState } from "react";
import { useBackDismiss } from "../lib/systemBack";
import { Keyboard, X } from "lucide-react";
import { isPhoneApp } from "../lib/pickedFiles";
import { useTr } from "../state/lang";

/** The event that opens the list from elsewhere (the command palette). */
const OPEN_SHORTCUTS_EVENT = "ps4upload:open-shortcuts";

export function openShortcuts(): void {
  window.dispatchEvent(new Event(OPEN_SHORTCUTS_EVENT));
}

/** ⌘ on a Mac, Ctrl elsewhere: for a shortcut shown in a hint. */
export const MOD_KEY = typeof navigator !== "undefined" && /Macintosh|Mac OS X/.test(navigator.userAgent) ? "⌘" : "Ctrl";

const MOD = MOD_KEY;

/** The keys the app knows, by section (i18n keys). Kept by hand: the list is short. */
export const SHORTCUTS: { section: string; items: { keys: string; key: string }[] }[] = [
  {
    section: "shortcuts_sec_everywhere",
    items: [
      { keys: `${MOD} + K`, key: "shortcuts_palette" },
      { keys: `${MOD === "⌘" ? "⌥" : "Alt"} + 1 … 9`, key: "shortcuts_switch_console" },
      { keys: "?", key: "shortcuts_help" },
      { keys: "Esc", key: "shortcuts_close" },
    ],
  },
  {
    section: "shortcuts_sec_lists",
    items: [
      { keys: "↑ ↓", key: "shortcuts_move" },
      { keys: "Enter", key: "shortcuts_open" },
      { keys: "Tab", key: "shortcuts_next" },
    ],
  },
  {
    section: "shortcuts_sec_files",
    items: [
      { keys: `${MOD} + A`, key: "shortcuts_files_select_all" },
      { keys: `${MOD} + C / ${MOD} + X`, key: "shortcuts_files_copy_cut" },
      { keys: `${MOD} + V`, key: "shortcuts_files_paste" },
      { keys: `Del / ${MOD} + ⌫`, key: "shortcuts_files_delete" },
      { keys: "F2", key: "shortcuts_files_rename" },
      { keys: `${MOD} + R`, key: "shortcuts_files_refresh" },
      { keys: "⌫", key: "shortcuts_files_up" },
      { keys: "Enter", key: "shortcuts_files_open" },
      { keys: "Esc", key: "shortcuts_files_clear" },
    ],
  },
  {
    section: "shortcuts_sec_collection",
    items: [{ keys: `${MOD} + R`, key: "shortcuts_collection_scan" }],
  },
];

/** A typed `?` here is text, not a shortcut. */
function typing(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  const tag = el?.tagName?.toLowerCase();
  return tag === "input" || tag === "textarea" || tag === "select" || !!el?.isContentEditable;
}

/** Press `?` for the list of keyboard shortcuts; Escape or a click outside closes it. Not on a
 *  phone: no keyboard to speak of. */
export function ShortcutsOverlay() {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  // Android's Back closes the list first.
  useBackDismiss(open, () => setOpen(false));
  const panelRef = useRef<HTMLDivElement>(null);
  const phone = isPhoneApp();

  useEffect(() => {
    if (phone) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "?" || e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
      e.preventDefault();
      setOpen((v) => !v);
    };
    const onOpen = () => setOpen(true);
    window.addEventListener("keydown", onKey);
    window.addEventListener(OPEN_SHORTCUTS_EVENT, onOpen);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener(OPEN_SHORTCUTS_EVENT, onOpen);
    };
  }, [phone]);

  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const id = window.setTimeout(() => panelRef.current?.focus({ preventScroll: true }), 0);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setOpen(false);
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      window.clearTimeout(id);
      document.removeEventListener("keydown", onKey);
      if (previous?.isConnected) previous.focus({ preventScroll: true });
    };
  }, [open]);

  if (phone || !open) return null;
  return (
    <div
      className="fixed inset-0 z-[60] flex items-center justify-center bg-black/50 p-3"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="shortcuts-title"
        tabIndex={-1}
        className="anim-pop surface-panel surface-float w-[460px] max-w-full overflow-hidden shadow-[var(--shadow-2)] outline-none"
      >
        <header className="flex items-center justify-between border-b border-[var(--color-border)] px-4 py-3">
          <h2 id="shortcuts-title" className="flex items-center gap-2 text-sm font-semibold">
            <Keyboard className="h-4 w-4 text-[var(--color-muted)]" aria-hidden />
            {tr("shortcuts_title")}
          </h2>
          <button
            type="button"
            onClick={() => setOpen(false)}
            aria-label={tr("close")}
            title={tr("close")}
            className="rounded-full p-1 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </header>
        <div className="max-h-[60vh] overflow-y-auto p-4 text-sm">
          {SHORTCUTS.map((s) => (
            <section key={s.section} className="mb-4 last:mb-0">
              <h3 className="mb-2 text-xs font-semibold text-[var(--color-muted)]">{tr(s.section)}</h3>
              <dl className="flex flex-col gap-1.5">
                {s.items.map((i) => (
                  <div key={i.key} className="flex items-center justify-between gap-3">
                    <dt>{tr(i.key)}</dt>
                    <dd>
                      <kbd
                        dir="ltr"
                        className="rounded border border-[var(--color-border)] bg-[var(--color-surface)] px-1.5 py-0.5 font-mono text-xs"
                      >
                        {i.keys}
                      </kbd>
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
