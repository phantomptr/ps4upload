import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Link, useSearchParams } from "react-router";
import { ALargeSmall, Activity, Bug, CheckCircle2, CircleHelp, Heart, Info, MonitorSmartphone, Moon, MoonStar, Search, Sparkles, Sun, Sunrise, type LucideIcon } from "lucide-react";
import { getTransferSettings, setWakeForUploads } from "../api/engine";
import { Card, EmptyState, PageHeader } from "../components";
import { Tabs, tabId } from "../components/Tabs";
import { Toggle } from "../components/Toggle";
import { AccessibilitySettings } from "../components/settings/AccessibilitySettings";
import { AppUpdatesCard } from "../components/settings/AppUpdatesCard";
import { UpdateRow } from "../layout/UpdateToast";
import { BackupSettings } from "../components/settings/BackupSettings";
import { ExperimentalSettings } from "../components/settings/ExperimentalSettings";
import { MinionSettings } from "../components/settings/MinionSettings";
import { PlayRoomSettings } from "../components/settings/PlayTogetherSettings";
import { ResetSettings } from "../components/settings/ResetSettings";
import { SidebarSettings } from "../components/settings/SidebarSettings";
import { TailscaleSettings } from "../components/tailscale/TailscaleSettings";
import { TvModeSettings } from "../components/settings/TvModeSettings";
import { KeepPs4AwakeSettings } from "../components/settings/KeepPs4AwakeSettings";
import { KeepAwakeSettings } from "../components/settings/KeepAwakeSettings";
import { LinuxGraphicsSettings } from "../components/settings/LinuxGraphicsSettings";
import { TraySettings } from "../components/settings/TraySettings";
import { SchedulesCard } from "../components/SchedulesCard";
import { t } from "../i18n";
import { isDesktopApp } from "../lib/desktop";
import { linuxGraphicsPossible } from "../lib/linuxGraphics";
import { ensureOsNotifyPermission } from "../lib/osNotify";
import { SETTINGS_TABS, settingsMatches, settingsTabOf, type SettingsTab } from "../lib/settingsSearch";
import { useEngineVersion } from "../lib/useEngineVersion";
import { LANGUAGES, useLangStore, useTr } from "../state/lang";
import { UI_SCALE_STEPS, cleanStartFolder, useSettings, type ThemeChoice } from "../state/settings";
import { MAX_PRUNE_DAYS, getNotifPruneDays, runNotificationAutoPrune, setNotifPruneDays } from "../state/notifications";
import type { LanguageCode } from "../i18n";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** One card of Settings, found by its title (in this language or English) and a few words. */
interface Entry {
  id: string;
  tab: SettingsTab;
  titleKey: string;
  words?: string[];
  node: ReactNode;
}

/**
 * Settings in sections: a rail on the left on a computer, tabs on top on a phone. `/settings?tab=ps4`
 * opens This PS4 (and every other section has its `?tab=`). The search finds a card in any
 * section.
 */
export default function Settings() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const tab = settingsTabOf(params.get("tab"));
  const [query, setQuery] = useState("");
  const entries = useEntries();
  const searching = query.trim() !== "";
  const found = useMemo(
    () =>
      entries.filter((e) =>
        settingsMatches(query, [tr(e.titleKey), t("en", e.titleKey), tr(`settings_tab_${e.tab}`), ...(e.words ?? [])]),
      ),
    [entries, query, tr],
  );
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_settings")} description={tr("settings_intro")} />
      <UpdateRow />
      <label className="relative block max-w-md">
        <span className="sr-only">{tr("settings_search")}</span>
        <Search
          className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
          aria-hidden
        />
        <input
          type="search"
          className={`${fieldClass} w-full ps-9 placeholder:text-[var(--color-muted)]`}
          placeholder={tr("settings_search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </label>
      {searching ? (
        <div className="flex flex-col gap-4" data-testid="settings-results">
          {found.length === 0 ? (
            <EmptyState icon={Search} title={tr("settings_no_match")} />
          ) : (
            found.map((e) => (
              <div key={e.id} className="flex flex-col gap-1">
                <p className="text-xs text-[var(--color-muted)]">{tr(`settings_tab_${e.tab}`)}</p>
                {e.node}
              </div>
            ))
          )}
        </div>
      ) : (
        <div className="flex flex-col gap-4">
          <Tabs
            tabs={SETTINGS_TABS.map((id) => ({ id, label: tr(`settings_tab_${id}`) }))}
            value={tab}
            onChange={(id) => setParams(id === "app" ? {} : { tab: id }, { replace: true })}
            ariaLabel={tr("settings_tabs_label")}
            idPrefix="settings"
            panelId="settings-panel"
          />
          <div
            id="settings-panel"
            role="tabpanel"
            aria-labelledby={tabId("settings", tab)}
            className="grid min-w-0 items-start gap-4 xl:grid-cols-2"
          >
            {entries
              .filter((e) => e.tab === tab)
              .map((e) => (
                <div key={e.id}>{e.node}</div>
              ))}
          </div>
        </div>
      )}
    </div>
  );
}

/** Every card, in its section's order. */
function useEntries(): Entry[] {
  const desktop = isDesktopApp();
  return [
    { id: "updates", tab: "app", titleKey: "update_title", words: ["update", "version", "release"], node: <AppUpdatesCard /> },
    { id: "language", tab: "app", titleKey: "language", words: ["language"], node: <LanguageCard /> },
    { id: "theme", tab: "app", titleKey: "theme_title", words: ["dark", "light", "theme"], node: <ThemeCard /> },
    { id: "scale", tab: "app", titleKey: "ui_scale_title", words: ["size", "zoom", "font"], node: <ScaleCard /> },
    {
      id: "a11y",
      tab: "app",
      titleKey: "a11y_title",
      words: ["motion", "contrast", "accessibility"],
      node: <AccessibilitySettings />,
    },
    {
      id: "playroom",
      tab: "app",
      titleKey: "room_title",
      words: ["play", "room", "friends", "invite", "router", "upnp", "port", "connection check"],
      node: <PlayRoomSettings />,
    },
    { id: "sidebar", tab: "sidebar", titleKey: "sidebar_title", words: ["pin", "hide", "menu"], node: <SidebarSettings /> },
    { id: "tv", tab: "sidebar", titleKey: "tv_mode", words: ["tv", "controller", "couch"], node: <TvModeSettings /> },
    {
      id: "notify",
      tab: "messages",
      titleKey: "notifications_title",
      words: ["toast", "notification", "message", "bell", "keep", "days"],
      node: <NotificationsCard />,
    },
    {
      id: "awake",
      tab: "messages",
      titleKey: "keep_awake",
      words: ["awake", "sleep", "screen"],
      node: <KeepAwakeSettings />,
    },
    ...(desktop
      ? [{ id: "tray", tab: "messages" as const, titleKey: "tray_title", words: ["tray", "menu bar", "close", "window"], node: <TraySettings /> }]
      : []),
    ...(linuxGraphicsPossible()
      ? [
          {
            id: "graphics",
            tab: "messages" as const,
            titleKey: "settings_card_linux_graphics",
            words: ["graphics", "gpu", "video", "decoding", "white", "blank", "linux"],
            node: <GraphicsCard />,
          },
        ]
      : []),
    { id: "backup", tab: "backup", titleKey: "backup_title", words: ["backup", "restore", "export"], node: <BackupSettings /> },
    { id: "reset", tab: "backup", titleKey: "settings_section_reset", words: ["reset", "delete", "erase", "start over"], node: <ResetSettings /> },
    { id: "minion", tab: "backup", titleKey: "minion_settings_title", words: ["minion", "phone", "browser"], node: <MinionSettings /> },
    {
      id: "tailscale",
      tab: "ps4",
      titleKey: "tn_settings_title",
      words: ["tailscale", "headscale", "vpn", "away", "remote"],
      node: (
        <TailscaleCard />
      ),
    },
    { id: "start", tab: "ps4", titleKey: "start_folder_title", words: ["folder", "files", "start"], node: <StartFolderCard /> },
    { id: "rest", tab: "ps4", titleKey: "rest_after_title", words: ["rest", "sleep", "power", "wake", "upload"], node: <RestCard /> },
    {
      id: "ps4-awake",
      tab: "ps4",
      titleKey: "keep_ps4_awake_mode",
      words: ["awake", "rest", "sleep", "standby"],
      node: <KeepPs4AwakeSettings />,
    },
    { id: "schedules", tab: "ps4", titleKey: "schedules_title", words: ["schedule", "backup", "cleanup"], node: <SchedulesCard /> },
    {
      id: "experimental",
      tab: "experimental",
      titleKey: "experimental_title",
      words: ["launch", "close", "experimental"],
      node: <ExperimentalSettings />,
    },
    { id: "activity", tab: "about", titleKey: "nav_activity", words: ["history"], node: <ActivityCard /> },
    { id: "bug", tab: "about", titleKey: "nav_bug_report", words: ["bug", "report", "logs"], node: <BugCard /> },
    { id: "about", tab: "about", titleKey: "about", words: ["version", "faq", "help", "thanks"], node: <AboutCard /> },
  ];
}

function GraphicsCard() {
  const tr = useTr();
  return (
    <Card title={tr("settings_card_linux_graphics", undefined, "Graphics")}>
      <LinuxGraphicsSettings />
    </Card>
  );
}

function TailscaleCard() {
  const tr = useTr();
  return (
    <Card title={tr("tn_settings_title")}>
      <TailscaleSettings />
    </Card>
  );
}

function LanguageCard() {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const setLang = useLangStore((s) => s.setLang);
  return (
    <Card title={tr("language")}>
      <label className="flex max-w-sm flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("language_hint")}</span>
        <select className={fieldClass} value={lang} onChange={(e) => setLang(e.target.value as LanguageCode)}>
          {LANGUAGES.map((l) => (
            <option key={l.code} value={l.code}>
              {l.label}
            </option>
          ))}
        </select>
      </label>
    </Card>
  );
}

/** Window, card and accent of each theme: literal colours, so every card previews its own theme
 *  whichever is showing. */
const THEME_OPTIONS: { value: ThemeChoice; icon: LucideIcon; swatch: string[] }[] = [
  { value: "light", icon: Sun, swatch: ["#f5f5f7", "#ffffff", "#0064d2"] },
  { value: "dark", icon: Moon, swatch: ["#1e1e20", "#2a2a2c", "#4da3ff"] },
  { value: "peach", icon: Sunrise, swatch: ["#fbf4ee", "#ffffff", "#c2410c"] },
  { value: "oled", icon: MoonStar, swatch: ["#000000", "#0e0e10", "#4da3ff"] },
  { value: "system", icon: MonitorSmartphone, swatch: ["#f5f5f7", "#1e1e20", "#4da3ff"] },
];

function ThemeCard() {
  const tr = useTr();
  const theme = useSettings((s) => s.theme);
  const setSettings = useSettings((s) => s.set);
  return (
    <Card title={tr("theme_title")}>
      <div className="grid gap-2 sm:grid-cols-2" role="group" aria-label={tr("theme_hint")}>
        {THEME_OPTIONS.map((o) => {
          const on = theme === o.value;
          const Icon = o.icon;
          return (
            <button
              key={o.value}
              type="button"
              onClick={() => setSettings({ theme: o.value })}
              aria-pressed={on}
              data-testid={`theme-${o.value}`}
              className={`flex w-full items-start gap-2 rounded-[var(--radius-card)] border p-3 text-start transition-colors ${
                on
                  ? "border-[var(--glass-edge)] bg-[var(--color-pill)] shadow-[var(--edge-highlight),var(--shadow-1)]"
                  : "border-[var(--color-border-strong)] hover:bg-[var(--color-surface)]"
              }`}
            >
              <span className="icon-disc !h-7 !w-7" aria-hidden>
                <Icon size={14} />
              </span>
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-2 text-sm font-medium">
                  {tr(`theme_${o.value}`)}
                  <span className="inline-flex overflow-hidden rounded-full border border-[var(--color-border-strong)]" aria-hidden>
                    {o.swatch.map((c, i) => (
                      <span key={i} className="h-3 w-3" style={{ background: c }} />
                    ))}
                  </span>
                </span>
                <span className="block text-xs text-[var(--color-muted)]">{tr(`theme_${o.value}_hint`)}</span>
              </span>
              {on && <CheckCircle2 size={14} aria-hidden className="shrink-0 text-[var(--color-accent-bright)]" />}
            </button>
          );
        })}
      </div>
    </Card>
  );
}

function ScaleCard() {
  const tr = useTr();
  const uiScale = useSettings((s) => s.uiScale);
  const setSettings = useSettings((s) => s.set);
  return (
    <Card title={tr("ui_scale_title")}>
      <div className="space-y-2">
        <p className="flex items-center gap-2 text-xs text-[var(--color-muted)]">
          <ALargeSmall size={14} aria-hidden />
          {tr("ui_scale_hint")}
        </p>
        <div className="flex flex-wrap gap-2" role="group" aria-label={tr("ui_scale_title")} data-testid="ui-scale">
          {UI_SCALE_STEPS.map((step) => {
            const on = Math.abs(step - uiScale) < 0.001;
            return (
              <button
                key={step}
                type="button"
                onClick={() => setSettings({ uiScale: step })}
                aria-pressed={on}
                className="chip min-h-8 min-w-[3rem] justify-center px-3 py-1.5 text-[13px] max-md:min-h-11"
              >
                {Math.round(step * 100)}%
                {step === 1 && <span className="ms-1 text-xs text-[var(--color-muted)]">{tr("ui_scale_default_word")}</span>}
              </button>
            );
          })}
        </div>
      </div>
    </Card>
  );
}

export function NotificationsCard() {
  const tr = useTr();
  const toasts = useSettings((s) => s.toasts);
  const systemNotify = useSettings((s) => s.systemNotify);
  const whatsNewNotice = useSettings((s) => s.whatsNewNotice);
  const setSettings = useSettings((s) => s.set);
  return (
    <Card title={tr("notifications_title")}>
      <div className="flex flex-col gap-3">
        <Toggle
          checked={toasts}
          onChange={(on) => setSettings({ toasts: on })}
          label={tr("notifications_toasts")}
          hint={tr("notifications_toasts_hint")}
        />
        {isDesktopApp() && (
          <Toggle
            checked={systemNotify}
            onChange={(on) => {
              setSettings({ systemNotify: on });
              if (on) void ensureOsNotifyPermission();
            }}
            label={tr("notifications_system")}
            hint={tr("notifications_system_hint")}
          />
        )}
        <Toggle
          checked={whatsNewNotice}
          onChange={(on) => setSettings({ whatsNewNotice: on })}
          label={tr("whats_new_notice_label")}
          hint={tr("whats_new_notice_hint")}
        />
        <NotifKeepDays />
      </div>
    </Card>
  );
}

/** How many days the bell keeps a notification (0 keeps them all). Applied when the box is left. */
function NotifKeepDays() {
  const tr = useTr();
  const [text, setText] = useState(() => String(getNotifPruneDays()));
  const apply = () => {
    const n = text.trim() === "" ? NaN : Number(text);
    setText(String(setNotifPruneDays(n)));
    runNotificationAutoPrune();
  };
  return (
    <label className="flex max-w-sm flex-col gap-1 text-sm">
      <span className="font-medium">{tr("notif_keep_days")}</span>
      <span className="text-xs text-[var(--color-muted)]">{tr("notif_keep_days_hint", { max: MAX_PRUNE_DAYS })}</span>
      <input
        type="number"
        inputMode="numeric"
        min={0}
        max={MAX_PRUNE_DAYS}
        step={1}
        className={`${fieldClass} w-28`}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={apply}
        onKeyDown={(e) => {
          if (e.key === "Enter") apply();
        }}
        data-testid="notif-keep-days"
      />
    </label>
  );
}

function RestCard() {
  const tr = useTr();
  const restAfterJobs = useSettings((s) => s.restAfterJobs);
  const setSettings = useSettings((s) => s.set);
  return (
    <Card title={tr("rest_after_title")}>
      <Toggle
        checked={restAfterJobs}
        onChange={(on) => setSettings({ restAfterJobs: on })}
        label={tr("rest_after_label")}
        hint={tr("rest_after_hint")}
        testId="rest-after-jobs"
      />
      <WakeToggle />
    </Card>
  );
}

/** Wake a resting PS4 for a waiting upload: kept by the engine, for every app that uses it. */
function WakeToggle() {
  const tr = useTr();
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    let gone = false;
    getTransferSettings({ quiet: true })
      .then((s) => {
        if (!gone) setOn(s.wakeForUploads);
      })
      .catch(() => {
        // No engine: nothing to set.
      });
    return () => {
      gone = true;
    };
  }, []);
  if (on === null) return null;
  const change = (next: boolean) => {
    setOn(next);
    setWakeForUploads(next).then(
      (s) => setOn(s.wakeForUploads),
      () => setOn(!next),
    );
  };
  return (
    <Toggle checked={on} onChange={change} label={tr("upload_wake_label")} hint={tr("upload_wake_hint")} testId="wake-for-uploads" />
  );
}

const linkClass =
  "mt-2 flex w-fit items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline";

function ActivityCard() {
  const tr = useTr();
  return (
    <Card title={tr("nav_activity")}>
      <p className="text-sm text-[var(--color-muted)]">{tr("activity_settings_hint")}</p>
      <Link to="/activity" className={linkClass}>
        <Activity className="h-4 w-4" aria-hidden />
        {tr("open_activity")}
      </Link>
    </Card>
  );
}

function BugCard() {
  const tr = useTr();
  return (
    <Card title={tr("nav_bug_report")}>
      <p className="text-sm text-[var(--color-muted)]">{tr("bug_report_settings_hint")}</p>
      <Link to="/bug-report" className={linkClass}>
        <Bug className="h-4 w-4" aria-hidden />
        {tr("open_bug_report")}
      </Link>
    </Card>
  );
}

function AboutCard() {
  const tr = useTr();
  const engine = useEngineVersion(15000);
  return (
    <Card title={tr("about")}>
      <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
        <dt className="text-[var(--color-muted)]">{tr("app_version")}</dt>
        <dd dir="ltr" className="font-mono">
          {__APP_VERSION__}
        </dd>
        <dt className="text-[var(--color-muted)]">{tr("engine_version")}</dt>
        <dd className="text-start">
          {engine.state === "up" && engine.version ? (
            <span dir="ltr" className="font-mono">
              {engine.version}
            </span>
          ) : engine.state === "checking" ? (
            tr("checking")
          ) : engine.state === "up" ? (
            tr("engine_running")
          ) : (
            tr("engine_down")
          )}
        </dd>
      </dl>
      <p className="mt-3 text-sm text-[var(--color-muted)]">{tr("early_version_note")}</p>
      <Link to="/faq?tab=about" className={linkClass}>
        <Info className="h-4 w-4" aria-hidden />
        {tr("open_about")}
      </Link>
      <Link to="/thanks" className={linkClass}>
        <Heart className="h-4 w-4" aria-hidden />
        {tr("thanks_nav")}
      </Link>
      <Link to="/faq" className={linkClass}>
        <CircleHelp className="h-4 w-4" aria-hidden />
        {tr("nav_faq")}
      </Link>
      <Link to="/faq?tab=whats-new" className={linkClass}>
        <Sparkles className="h-4 w-4" aria-hidden />
        {tr("about_whats_new_link")}
      </Link>
    </Card>
  );
}

/** The PS4 folder Files opens in: kept when it is a full path ("/data/pkg"), cleared when empty. */
function StartFolderCard() {
  const tr = useTr();
  const saved = useSettings((s) => s.startFolder);
  const setSettings = useSettings((s) => s.set);
  const [text, setText] = useState(saved);
  const trimmed = text.trim();
  const bad = trimmed !== "" && !trimmed.startsWith("/");
  const save = () => {
    if (bad) return;
    const clean = cleanStartFolder(trimmed);
    setSettings({ startFolder: clean });
    setText(clean);
  };
  return (
    <Card title={tr("start_folder_title")}>
      <label className="flex max-w-md flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("start_folder_hint")}</span>
        <input
          className={`${fieldClass} font-mono`}
          dir="ltr"
          value={text}
          placeholder="/data"
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          aria-invalid={bad}
          onChange={(e) => setText(e.target.value)}
          onBlur={save}
          onKeyDown={(e) => {
            if (e.key === "Enter") save();
          }}
        />
      </label>
      {bad && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {tr("start_folder_bad")}
        </p>
      )}
      {!bad && saved && trimmed === saved && (
        <p className="mt-2 text-xs text-[var(--color-muted)]">{tr("start_folder_saved", { folder: saved })}</p>
      )}
    </Card>
  );
}
