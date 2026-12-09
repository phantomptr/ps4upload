/**
 * Notifications: one screen, three tabs, as on the sibling app.
 *   This app  - what PS4Upload told you (uploads, installs, sends, saves that ended; an update
 *               waiting). The bell in the top bar shows the newest few and links here.
 *   On the PS4 - the messages the helper put on the PS4's screen.
 *   Settings  - in-app messages, system notifications, What's new.
 */
import { useMemo } from "react";
import { Link, useSearchParams } from "react-router";
import { Bell, Settings2, Sparkles, Trash2, Tv } from "lucide-react";
import { Button } from "../components";
import { PageHeader } from "../components/Card";
import { EmptyState } from "../components/EmptyState";
import { NeedConsole } from "../components/NeedConsole";
import { PS4Messages } from "../components/PS4Messages";
import { OutcomeIcon } from "../layout/NotificationInbox";
import { useActivity } from "../state/activity";
import { useUpdateWaiting } from "../state/appUpdates";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { NotificationsCard } from "./Settings";

type Tab = "app" | "ps4" | "settings";

export function notifTabOf(v: string | null): Tab {
  return v === "ps4" || v === "settings" ? v : "app";
}

function when(ms: number | null | undefined): string {
  if (!ms) return "";
  try {
    return new Date(ms).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  } catch {
    return "";
  }
}

function AppList() {
  const tr = useTr();
  const entries = useActivity((s) => s.entries);
  const clear = useActivity((s) => s.clear);
  const waiting = useUpdateWaiting();
  const ended = useMemo(
    () => entries.filter((e) => e.outcome !== "running").sort((a, b) => (b.endedAt ?? 0) - (a.endedAt ?? 0)),
    [entries],
  );
  if (ended.length === 0 && !waiting) {
    return <EmptyState icon={Bell} title={tr("inbox_empty")} />;
  }
  return (
    <div className="flex flex-col gap-3">
      {ended.length > 0 && (
        <div className="flex justify-end">
          <Button variant="ghost" leftIcon={<Trash2 className="h-4 w-4" aria-hidden />} onClick={() => clear((e) => e.outcome !== "running")}>
            {tr("notifications_clear")}
          </Button>
        </div>
      )}
      <ul className="flex flex-col gap-2" data-testid="notif-app-list">
        {waiting && (
          <li>
            <Link
              to="/settings"
              className="elev-1 flex items-center gap-3 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-accent-soft)] px-4 py-3 text-sm"
            >
              <Sparkles size={18} aria-hidden className="shrink-0 text-[var(--color-accent)]" />
              <span className="min-w-0 flex-1">{tr("update_available_button", { version: waiting })}</span>
            </Link>
          </li>
        )}
        {ended.map((e) => (
          <li
            key={e.id}
            className="flex items-start gap-3 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 py-3"
          >
            <span className="mt-0.5">
              <OutcomeIcon e={e} />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-sm font-medium" dir="auto">
                {e.label || tr(`activity_kind_${e.kind}`)}
              </span>
              <span className="block text-xs text-[var(--color-muted)]">
                {tr(`activity_kind_${e.kind}`)}
                {e.endedAt ? ` · ${when(e.endedAt)}` : ""}
              </span>
              {e.outcome === "failed" && (e.errorKey || e.error) && (
                <span className="error-text mt-1 block text-xs text-[var(--color-bad)]">{e.errorKey ? tr(e.errorKey) : e.error}</span>
              )}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export default function Notifications() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const tab = notifTabOf(params.get("tab"));
  const ps4 = useSelectedConsole();
  const tabs: { id: Tab; key: string; icon: typeof Bell }[] = [
    { id: "app", key: "notif_tab_app", icon: Bell },
    { id: "ps4", key: "notif_tab_ps4", icon: Tv },
    { id: "settings", key: "nav_settings", icon: Settings2 },
  ];
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("notifications_screen")} description={tr("notifications_intro")} />
      <div className="flex flex-wrap gap-2" role="tablist" aria-label={tr("notifications_screen")}>
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            role="tab"
            aria-selected={tab === t.id}
            data-active={tab === t.id ? "true" : undefined}
            onClick={() => setParams(t.id === "app" ? {} : { tab: t.id }, { replace: true })}
            className="chip min-h-9 gap-1.5 px-4 text-sm"
          >
            <t.icon className="h-4 w-4" aria-hidden />
            {tr(t.key)}
          </button>
        ))}
      </div>
      {tab === "app" && <AppList />}
      {tab === "ps4" && (ps4 ? <PS4Messages key={ps4.addr} addr={ps4.addr} /> : <NeedConsole />)}
      {tab === "settings" && <NotificationsCard />}
    </div>
  );
}
