/**
 * The bell in the top bar: the newest few notifications (state/notifications.ts), with a count of
 * the unread ones. Opening it marks only the ones it shows read. Each row can be removed; Clear
 * all removes them all; See all opens the Notifications screen, which lists every one.
 */
import { useEffect, useRef, useState } from "react";
import { useBackDismiss } from "../lib/systemBack";
import { Link, useNavigate } from "react-router";
import { Bell, Trash2, X } from "lucide-react";
import { useTr } from "../state/lang";
import { unreadOf, useNotifications, type AppNotification } from "../state/notifications";
import { NotificationItem, useSeenWhileOpen } from "./notificationList";

/** How many of the newest the bell shows; the rest are on the Notifications screen. */
export const PEEK_COUNT = 8;

/** The unread ids among the ones the bell shows. */
export function peekUnreadIds(entries: readonly Pick<AppNotification, "id" | "read">[]): string[] {
  return entries
    .slice(0, PEEK_COUNT)
    .filter((e) => !e.read)
    .map((e) => e.id);
}

export function NotificationInbox() {
  const tr = useTr();
  const navigate = useNavigate();
  const entries = useNotifications((s) => s.entries);
  const markRead = useNotifications((s) => s.markRead);
  const remove = useNotifications((s) => s.remove);
  const clear = useNotifications((s) => s.clear);
  const [open, setOpen] = useState(false);
  // Android's Back closes the list first.
  useBackDismiss(open, () => setOpen(false));
  const wrapper = useRef<HTMLDivElement | null>(null);
  const button = useRef<HTMLButtonElement | null>(null);
  const unread = unreadOf(entries);
  const peek = entries.slice(0, PEEK_COUNT);
  const seen = useSeenWhileOpen(open, peekUnreadIds(entries), markRead);

  useEffect(() => {
    if (!open) return;
    const outside = (e: Event) => {
      if (e.target instanceof Node && wrapper.current?.contains(e.target)) return;
      setOpen(false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        button.current?.focus();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", key);
    };
  }, [open]);

  const go = (to: string) => {
    setOpen(false);
    navigate(to);
  };

  const label = unread > 0 ? tr("inbox_title_unread", { count: unread }) : tr("inbox_title");
  return (
    <div
      className="relative"
      ref={wrapper}
      // Tab past the last link: the list closes rather than hanging open behind the focus.
      onBlur={(e) => {
        if (open && e.relatedTarget instanceof Node && !e.currentTarget.contains(e.relatedTarget)) setOpen(false);
      }}
    >
      <button
        ref={button}
        type="button"
        aria-label={label}
        title={label}
        aria-expanded={open}
        aria-haspopup="dialog"
        data-testid="inbox-bell"
        onClick={() => setOpen((v) => !v)}
        className="icon-orb-button relative"
      >
        <Bell size={18} aria-hidden />
        {unread > 0 && (
          <span
            aria-hidden
            data-testid="inbox-badge"
            className="absolute -end-0.5 -top-0.5 grid h-[1.125rem] min-w-[1.125rem] place-items-center rounded-full bg-[image:var(--accent-fill)] px-1 text-[0.625rem] font-semibold text-[var(--color-accent-contrast)]"
          >
            {unread > 9 ? "9+" : unread}
          </span>
        )}
      </button>
      {open && (
        <div
          role="dialog"
          aria-label={tr("inbox_title")}
          className="glass-float elev-2 anim-pop fixed inset-x-3 top-[calc(var(--safe-top)_+_3.75rem)] z-50 flex max-h-[70vh] flex-col overflow-hidden rounded-[var(--radius-card)] md:absolute md:inset-x-auto md:end-0 md:top-[calc(100%+0.5rem)] md:w-[22rem]"
        >
          <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--color-border)] px-3 py-2">
            <h2 className="min-w-0 truncate text-sm font-semibold">{tr("inbox_title")}</h2>
            <div className="flex shrink-0 items-center gap-1">
              {entries.length > 0 && (
                <button
                  type="button"
                  onClick={clear}
                  className="inline-flex min-h-8 items-center gap-1 rounded-full px-2 text-xs text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)] max-md:min-h-11"
                >
                  <Trash2 size={12} aria-hidden />
                  {tr("notifications_clear")}
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  setOpen(false);
                  button.current?.focus();
                }}
                aria-label={tr("close")}
                title={tr("close")}
                className="rounded-full p-1.5 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)] max-md:p-2.5"
              >
                <X size={14} aria-hidden />
              </button>
            </div>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-1.5">
            {peek.length === 0 ? (
              <p className="px-2 py-6 text-center text-sm text-[var(--color-muted)]">{tr("inbox_empty")}</p>
            ) : (
              <ul className="space-y-0.5" data-testid="inbox-list">
                {peek.map((n) => (
                  <NotificationItem
                    key={n.id}
                    compact
                    n={n}
                    isNew={seen.has(n.id)}
                    onJump={go}
                    onRemove={() => remove(n.id)}
                  />
                ))}
              </ul>
            )}
          </div>
          <div className="shrink-0 border-t border-[var(--color-border)] px-3 py-2">
            <Link
              to="/notifications"
              onClick={() => setOpen(false)}
              className="inline-flex min-h-8 items-center text-xs font-medium text-[var(--color-accent-bright)] hover:underline max-md:min-h-11"
            >
              {entries.length > PEEK_COUNT ? tr("notif_see_all_count", { count: entries.length }) : tr("home_see_all")}
            </Link>
          </div>
        </div>
      )}
    </div>
  );
}
