/**
 * What the bell panel and the "This app" tab of the Notifications screen share, so the two read
 * as one thing: the same row, the same level icons, the same rule for read.
 *
 * The rule: a list you look at is read. Opening the bell, or showing the tab, marks what it shows
 * read (only that: the bell shows the newest few, so older unread ones stay unread). The rows that
 * were new keep their dot until the list closes, so you can still see what came in.
 */
import { useEffect, useState } from "react";
import { AlertTriangle, ArrowRight, CheckCircle2, Info, X, XCircle } from "lucide-react";
import type { Translator } from "../state/lang";
import { useTr } from "../state/lang";
import type { AppNotification, NotificationLevel } from "../state/notifications";

/** The ids to keep marked as new: those kept already plus the unread ones now. Returns `prev`
 *  itself when nothing is added, so a state update is a no-op. */
export function addSeen<T>(prev: ReadonlySet<T>, unread: readonly T[]): ReadonlySet<T> {
  if (unread.every((id) => prev.has(id))) return prev;
  const next = new Set(prev);
  for (const id of unread) next.add(id);
  return next;
}

/** While `open`, marks the unread ids the list shows read shortly after they show (including
 *  what arrives while it stays open). Returns the ids that were unread at some point while open:
 *  the rows that keep their dot. Reset when the list closes. */
export function useSeenWhileOpen(
  open: boolean,
  unread: readonly string[],
  markRead: (ids: readonly string[]) => void,
): ReadonlySet<string> {
  const [seen, setSeen] = useState<ReadonlySet<string>>(() => new Set());
  const key = unread.join("|");
  useEffect(() => {
    if (!open) {
      setSeen((prev) => (prev.size === 0 ? prev : new Set()));
      return;
    }
    if (unread.length === 0) return;
    setSeen((prev) => addSeen(prev, unread));
    const shown = [...unread];
    const id = window.setTimeout(() => markRead(shown), 200);
    return () => window.clearTimeout(id);
    // `key` stands for `unread`: the array is new each render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, key, markRead]);
  return seen;
}

/** The words of a notification in the app's language now. */
export function notificationText(
  tr: Translator,
  n: AppNotification,
): { title: string; sub?: string; body?: string; error?: string } {
  const what = n.kind ? tr(`activity_kind_${n.kind}`) : undefined;
  const title = n.titleKey ? tr(n.titleKey, n.vars) : n.title || what || "";
  const body = n.bodyKey ? tr(n.bodyKey, n.vars) : n.body;
  const error = n.errorKey ? tr(n.errorKey) : n.error;
  // A job's row: its name, then what kind of job it was.
  const sub = n.kind && title !== what ? what : undefined;
  return { title, sub, body, error };
}

export function LevelIcon({ level, size = 16 }: { level: NotificationLevel; size?: number }) {
  const cls = "mt-0.5 shrink-0";
  if (level === "success") return <CheckCircle2 size={size} aria-hidden className={`${cls} text-[var(--color-good)]`} />;
  if (level === "warning") return <AlertTriangle size={size} aria-hidden className={`${cls} text-[var(--color-warn)]`} />;
  if (level === "error") return <XCircle size={size} aria-hidden className={`${cls} text-[var(--color-bad)]`} />;
  return <Info size={size} aria-hidden className={`${cls} text-[var(--color-muted)]`} />;
}

function when(ms: number): string {
  try {
    return new Date(ms).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  } catch {
    return "";
  }
}

/** One notification, in the bell panel (`compact`) or on the Notifications screen. */
export function NotificationItem({
  n,
  isNew,
  onJump,
  onRemove,
  compact = false,
}: {
  n: AppNotification;
  /** Unread when the list was opened: shows the dot. */
  isNew: boolean;
  onJump: (link: string) => void;
  onRemove: () => void;
  compact?: boolean;
}) {
  const tr = useTr();
  const { title, sub, body, error } = notificationText(tr, n);
  return (
    <li
      data-testid="notification-row"
      data-new={isNew || undefined}
      className={`group flex items-start gap-2.5 rounded-[var(--radius-field)] ${compact ? "px-2 py-2" : "px-4 py-3"} ${
        isNew ? "bg-[var(--color-accent-soft)]" : ""
      }`}
    >
      <LevelIcon level={n.level} />
      <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
        <div className="flex items-start gap-2">
          <span className={`min-w-0 flex-1 text-sm ${compact ? "" : "font-medium"}`} dir="auto">
            {title}
          </span>
          {isNew && (
            <span
              className="mt-1.5 h-2 w-2 shrink-0 rounded-full bg-[var(--color-accent-bright)]"
              title={tr("notif_new")}
              aria-label={tr("notif_new")}
            />
          )}
        </div>
        {body && <span className="mt-0.5 block text-xs text-[var(--color-muted)]">{body}</span>}
        {error && <span className="error-text mt-0.5 block text-xs text-[var(--color-bad)]">{error}</span>}
        <span className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-[var(--color-muted)]">
          <span>{[sub, when(n.ts)].filter(Boolean).join(" · ")}</span>
          {n.link && (
            <button
              type="button"
              onClick={() => onJump(n.link!)}
              className="inline-flex items-center gap-0.5 font-medium text-[var(--color-accent-bright)] hover:underline max-md:min-h-8"
            >
              {n.link.startsWith("/bug-report") ? tr("notif_report") : tr("notif_open")}
              <ArrowRight size={11} className="rtl:rotate-180" aria-hidden />
            </button>
          )}
        </span>
      </div>
      <button
        type="button"
        onClick={onRemove}
        aria-label={tr("notif_remove")}
        title={tr("notif_remove")}
        className="-me-1 shrink-0 rounded-full p-1 text-[var(--color-muted)] opacity-0 transition-opacity hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)] focus-visible:opacity-100 group-hover:opacity-100 [@media(hover:none)]:opacity-100 max-md:p-2"
      >
        <X size={13} aria-hidden />
      </button>
    </li>
  );
}
