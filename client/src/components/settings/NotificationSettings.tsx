import { useState } from "react";
import { Bell } from "lucide-react";
import { Card } from "../Card";
import { Toggle } from "../Toggle";
import { isDesktopApp } from "../../lib/desktop";
import { ensureOsNotifyPermission } from "../../lib/osNotify";
import { useTr } from "../../state/lang";
import { getNotifPruneDays, runNotificationAutoPrune, setNotifPruneDays } from "../../state/notifications";
import { useSettings } from "../../state/settings";

/** The Settings tab of the Notifications screen. */
export function NotificationsCard() {
  const tr = useTr();
  return (
    <Card title={tr("notifications_title")}>
      <NotificationSettings />
    </Card>
  );
}

/** Settings › Notifications: the system's and the app's own messages, and how long the bell keeps
 *  them. */
export function NotificationSettings() {
  const tr = useTr();
  const toasts = useSettings((s) => s.toasts);
  const systemNotify = useSettings((s) => s.systemNotify);
  const whatsNewNotice = useSettings((s) => s.whatsNewNotice);
  const setSettings = useSettings((s) => s.set);
  return (
    <>
      <div className="grid gap-3">
        {isDesktopApp() && (
          <Toggle
            checked={systemNotify}
            onChange={(on) => {
              setSettings({ systemNotify: on });
              if (on) void ensureOsNotifyPermission();
            }}
            label={
              <span className="inline-flex items-center gap-2 font-medium">
                <Bell size={14} aria-hidden />
                {tr("notifications_system")}
              </span>
            }
            hint={tr("notifications_system_hint")}
          />
        )}
        <Toggle
          checked={toasts}
          onChange={(on) => setSettings({ toasts: on })}
          label={tr("notifications_toasts")}
          hint={tr("notifications_toasts_hint")}
        />
        <Toggle
          checked={whatsNewNotice}
          onChange={(on) => setSettings({ whatsNewNotice: on })}
          label={tr("whats_new_notice_label")}
          hint={tr("whats_new_notice_hint")}
        />
      </div>
      <div className="my-3 border-t border-[var(--color-border)]" />
      <KeepDays />
    </>
  );
}

const KEEP_CHOICES = [7, 30, 90, 0];

/** How long the bell keeps a notification (0: all of them). A number of days set another way
 *  (an older version, a restored backup) is shown as one more choice. */
function KeepDays() {
  const tr = useTr();
  const [days, setDays] = useState(getNotifPruneDays);
  const [choices] = useState(() => (KEEP_CHOICES.includes(days) ? KEEP_CHOICES : [days, ...KEEP_CHOICES]));
  return (
    <div className="space-y-2 text-sm" data-testid="notif-keep-days">
      <p className="text-xs text-[var(--color-muted)]">{tr("notif_prune_hint")}</p>
      <div className="flex flex-wrap gap-2">
        {choices.map((d) => (
          <button
            key={d}
            type="button"
            onClick={() => {
              setDays(setNotifPruneDays(d));
              runNotificationAutoPrune();
            }}
            aria-pressed={days === d}
            className="chip min-h-8 px-3.5 text-xs max-md:min-h-11 max-md:px-4"
          >
            {KEEP_CHOICES.includes(d) ? tr(d === 0 ? "settings_retention_never" : `settings_retention_${d}`) : d}
          </button>
        ))}
      </div>
    </div>
  );
}
