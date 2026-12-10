/**
 * The bell in the top bar: the jobs that ended lately (uploads, installs, sends, saves), newest
 * first, with a count of the ones that ended since the bell was last opened. The whole history
 * is on the Activity screen.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { useBackDismiss } from "../lib/systemBack";
import { Link } from "react-router";
import { Bell, CircleAlert, CircleCheck, CircleSlash, Loader2, Sparkles } from "lucide-react";
import { useUpdateWaiting } from "../state/appUpdates";
import { useTr } from "../state/lang";
import { useActivity } from "../state/activity";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import type { ActivityEntry } from "../lib/activity";

const SEEN_KEY = "ps4upload.inbox.seen.v1";
const SHOWN = 20;

/** The entries the bell lists: running ones first, then the last ended ones. */
export function inboxEntries(entries: readonly ActivityEntry[]): ActivityEntry[] {
  const running = entries.filter((e) => e.outcome === "running");
  const ended = entries
    .filter((e) => e.outcome !== "running")
    .sort((a, b) => (b.endedAt ?? 0) - (a.endedAt ?? 0));
  return [...running, ...ended].slice(0, SHOWN);
}

/** How many entries ended after `seenAt`. */
export function unreadCount(entries: readonly ActivityEntry[], seenAt: number): number {
  return entries.filter((e) => e.outcome !== "running" && (e.endedAt ?? 0) > seenAt).length;
}

export function OutcomeIcon({ e }: { e: ActivityEntry }) {
  if (e.outcome === "running")
    return <Loader2 size={16} className="shrink-0 animate-spin text-[var(--color-accent-bright)]" aria-hidden />;
  if (e.outcome === "done") return <CircleCheck size={16} className="shrink-0 text-[var(--color-good)]" aria-hidden />;
  if (e.outcome === "failed") return <CircleAlert size={16} className="shrink-0 text-[var(--color-bad)]" aria-hidden />;
  return <CircleSlash size={16} className="shrink-0 text-[var(--color-muted)]" aria-hidden />;
}

export function NotificationInbox() {
  const tr = useTr();
  const entries = useActivity((s) => s.entries);
  const [open, setOpen] = useState(false);
  // Android's Back closes the list first.
  useBackDismiss(open, () => setOpen(false));
  const [seenAt, setSeenAt] = useState(() => Number(safeGetItem(SEEN_KEY)) || 0);
  const wrapper = useRef<HTMLDivElement | null>(null);
  const button = useRef<HTMLButtonElement | null>(null);
  const shown = useMemo(() => inboxEntries(entries), [entries]);
  const waiting = useUpdateWaiting();
  const unread = unreadCount(entries, seenAt) + (waiting ? 1 : 0);

  const markSeen = () => {
    const now = Date.now();
    setSeenAt(now);
    safeSetItem(SEEN_KEY, String(now));
  };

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

  const time = (ms: number | null) => {
    if (!ms) return "";
    try {
      return new Date(ms).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
    } catch {
      return "";
    }
  };

  const label = unread > 0 ? tr("inbox_title_unread", { count: unread }) : tr("inbox_title");
  return (
    <div className="relative" ref={wrapper}>
      <button
        ref={button}
        type="button"
        aria-label={label}
        title={label}
        aria-expanded={open}
        aria-haspopup="dialog"
        data-testid="inbox-bell"
        onClick={() => {
          setOpen((v) => !v);
          if (!open) markSeen();
        }}
        className="icon-orb-button relative"
      >
        <Bell size={18} aria-hidden />
        {unread > 0 && (
          <span
            aria-hidden
            className="absolute -end-0.5 -top-0.5 grid h-[1.125rem] min-w-[1.125rem] place-items-center rounded-full bg-[var(--color-accent)] px-1 text-[0.625rem] font-semibold text-[var(--color-accent-contrast)]"
          >
            {unread > 9 ? "9+" : unread}
          </span>
        )}
      </button>
      {open && (
        <div
          role="dialog"
          aria-label={tr("inbox_title")}
          className="glass-float elev-2 anim-pop fixed inset-x-3 top-[calc(var(--safe-top)_+_3.75rem)] z-50 max-h-[70vh] overflow-y-auto rounded-[var(--radius-card)] p-2 md:absolute md:inset-x-auto md:end-0 md:top-[calc(100%+0.5rem)] md:w-[22rem]"
        >
          <div className="flex items-center justify-between px-2 pb-2 pt-1">
            <h2 className="text-sm font-semibold">{tr("inbox_title")}</h2>
            <Link
              to="/notifications"
              onClick={() => setOpen(false)}
              className="text-xs font-medium text-[var(--color-accent-bright)] hover:underline"
            >
              {tr("home_see_all")}
            </Link>
          </div>
          {waiting && (
            <Link
              to="/settings"
              onClick={() => setOpen(false)}
              data-testid="inbox-update"
              className="mb-1 flex items-center gap-2.5 rounded-[var(--radius-field)] bg-[var(--color-accent-soft)] px-2 py-2 text-sm hover:bg-[var(--color-surface-3)]"
            >
              <Sparkles size={16} aria-hidden className="shrink-0 text-[var(--color-accent)]" />
              <span className="min-w-0 flex-1 truncate">{tr("update_available_button", { version: waiting })}</span>
            </Link>
          )}
          {shown.length === 0 && !waiting ? (
            <p className="px-2 py-6 text-center text-sm text-[var(--color-muted)]">{tr("inbox_empty")}</p>
          ) : (
            <ul className="space-y-0.5">
              {shown.map((e) => (
                <li
                  key={e.id}
                  className="flex items-start gap-2.5 rounded-[var(--radius-field)] px-2 py-2 hover:bg-[var(--color-surface-3)]"
                >
                  <span className="mt-0.5">
                    <OutcomeIcon e={e} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm" dir="auto">
                      {e.label || tr(`activity_kind_${e.kind}`)}
                    </span>
                    <span className="block truncate text-xs text-[var(--color-muted)]">
                      {tr(`activity_kind_${e.kind}`)}
                      {e.endedAt ? ` · ${time(e.endedAt)}` : ""}
                    </span>
                    {e.outcome === "failed" && (e.errorKey || e.error) && (
                      <span className="mt-0.5 block text-xs text-[var(--color-bad)]">
                        {e.errorKey ? tr(e.errorKey) : e.error}
                      </span>
                    )}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
