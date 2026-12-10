/**
 * Notifications: one screen, three tabs, as on the sibling app.
 *   This app  - what PS4Upload told you (jobs that ended, a newer version, a helper that does not
 *               match this app), kept between starts. The bell shows the newest few and links here.
 *   On the PS4 - the messages the helper put on the PS4's screen.
 *   Settings  - in-app messages, system notifications, What's new.
 */
import { useNavigate, useSearchParams } from "react-router";
import { Bell, Settings2, Trash2, Tv } from "lucide-react";
import { Button } from "../components";
import { PageHeader } from "../components/Card";
import { EmptyState } from "../components/EmptyState";
import { NeedConsole } from "../components/NeedConsole";
import { PS4Messages } from "../components/PS4Messages";
import { NotificationItem, useSeenWhileOpen } from "../layout/notificationList";
import { useTr } from "../state/lang";
import { useNotifications } from "../state/notifications";
import { useSelectedConsole } from "../state/selectedConsole";
import { NotificationsCard } from "./Settings";

type Tab = "app" | "ps4" | "settings";

export function notifTabOf(v: string | null): Tab {
  return v === "ps4" || v === "settings" ? v : "app";
}

/** Every notification the bell keeps; showing them marks them read. */
function AppList() {
  const tr = useTr();
  const navigate = useNavigate();
  const entries = useNotifications((s) => s.entries);
  const markRead = useNotifications((s) => s.markRead);
  const remove = useNotifications((s) => s.remove);
  const clear = useNotifications((s) => s.clear);
  const seen = useSeenWhileOpen(
    true,
    entries.filter((e) => !e.read).map((e) => e.id),
    markRead,
  );
  if (entries.length === 0) {
    return <EmptyState icon={Bell} title={tr("inbox_empty")} />;
  }
  return (
    <div className="flex flex-col gap-3">
      <div className="flex justify-end">
        <Button variant="ghost" leftIcon={<Trash2 className="h-4 w-4" aria-hidden />} onClick={clear}>
          {tr("notifications_clear")}
        </Button>
      </div>
      <ul
        className="flex flex-col divide-y divide-[var(--color-border)] overflow-hidden rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)]"
        data-testid="notif-app-list"
      >
        {entries.map((n) => (
          <NotificationItem
            key={n.id}
            n={n}
            isNew={seen.has(n.id)}
            onJump={(to) => navigate(to)}
            onRemove={() => remove(n.id)}
          />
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
