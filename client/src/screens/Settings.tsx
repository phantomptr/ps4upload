import { useMemo, useState, type ReactNode } from "react";
import { Link, useSearchParams } from "react-router";
import { Activity, Bug, CircleHelp, Heart, Info, Search, Sparkles } from "lucide-react";
import { Card, EmptyState, PageHeader } from "../components";
import { Tabs, tabId } from "../components/Tabs";
import { Toggle } from "../components/Toggle";
import { AccessibilitySettings } from "../components/settings/AccessibilitySettings";
import { AppUpdatesCard } from "../components/settings/AppUpdatesCard";
import { BackupSettings } from "../components/settings/BackupSettings";
import { ExperimentalSettings } from "../components/settings/ExperimentalSettings";
import { MinionSettings } from "../components/settings/MinionSettings";
import { SidebarSettings } from "../components/settings/SidebarSettings";
import { TvModeSettings } from "../components/settings/TvModeSettings";
import { TraySettings } from "../components/settings/TraySettings";
import { SchedulesCard } from "../components/SchedulesCard";
import { t } from "../i18n";
import { isDesktopApp } from "../lib/desktop";
import { ensureOsNotifyPermission } from "../lib/osNotify";
import { SETTINGS_TABS, settingsMatches, settingsTabOf, type SettingsTab } from "../lib/settingsSearch";
import { useEngineVersion } from "../lib/useEngineVersion";
import { LANGUAGES, useLangStore, useTr } from "../state/lang";
import { THEME_CHOICES, UI_SCALE_STEPS, cleanStartFolder, useSettings, type ThemeChoice } from "../state/settings";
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
        <div className="flex flex-col gap-4 md:flex-row md:items-start">
          <Tabs
            tabs={SETTINGS_TABS.map((id) => ({ id, label: tr(`settings_tab_${id}`) }))}
            value={tab}
            onChange={(id) => setParams(id === "app" ? {} : { tab: id }, { replace: true })}
            ariaLabel={tr("settings_tabs_label")}
            idPrefix="settings"
            panelId="settings-panel"
            vertical
            className="md:sticky md:top-4 md:w-48 md:shrink-0 md:flex-col md:flex-nowrap"
          />
          <div
            id="settings-panel"
            role="tabpanel"
            aria-labelledby={tabId("settings", tab)}
            className="flex min-w-0 flex-1 flex-col gap-4"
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
    { id: "sidebar", tab: "sidebar", titleKey: "sidebar_title", words: ["pin", "hide", "menu"], node: <SidebarSettings /> },
    { id: "tv", tab: "sidebar", titleKey: "tv_mode", words: ["tv", "controller", "couch"], node: <TvModeSettings /> },
    {
      id: "notify",
      tab: "messages",
      titleKey: "notifications_title",
      words: ["toast", "notification", "message"],
      node: <NotificationsCard />,
    },
    ...(desktop
      ? [{ id: "tray", tab: "messages" as const, titleKey: "tray_title", words: ["tray", "menu bar", "close", "window"], node: <TraySettings /> }]
      : []),
    { id: "backup", tab: "backup", titleKey: "backup_title", words: ["backup", "restore", "export"], node: <BackupSettings /> },
    { id: "minion", tab: "backup", titleKey: "minion_settings_title", words: ["minion", "phone", "browser"], node: <MinionSettings /> },
    { id: "start", tab: "ps4", titleKey: "start_folder_title", words: ["folder", "files", "start"], node: <StartFolderCard /> },
    { id: "rest", tab: "ps4", titleKey: "rest_after_title", words: ["rest", "sleep", "power"], node: <RestCard /> },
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

function ThemeCard() {
  const tr = useTr();
  const theme = useSettings((s) => s.theme);
  const setSettings = useSettings((s) => s.set);
  return (
    <Card title={tr("theme_title")}>
      <label className="flex max-w-sm flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("theme_hint")}</span>
        <select className={fieldClass} value={theme} onChange={(e) => setSettings({ theme: e.target.value as ThemeChoice })}>
          {THEME_CHOICES.map((c) => (
            <option key={c} value={c}>
              {tr(`theme_${c}`)}
            </option>
          ))}
        </select>
      </label>
    </Card>
  );
}

function ScaleCard() {
  const tr = useTr();
  const uiScale = useSettings((s) => s.uiScale);
  const setSettings = useSettings((s) => s.set);
  return (
    <Card title={tr("ui_scale_title")}>
      <label className="flex max-w-sm flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("ui_scale_hint")}</span>
        <select
          className={fieldClass}
          value={String(uiScale)}
          data-testid="ui-scale"
          onChange={(e) => setSettings({ uiScale: Number(e.target.value) })}
        >
          {UI_SCALE_STEPS.map((s) => {
            const pct = `${Math.round(s * 100)}%`;
            return (
              <option key={s} value={String(s)}>
                {s === 1 ? tr("ui_scale_default", { pct }) : pct}
              </option>
            );
          })}
        </select>
      </label>
    </Card>
  );
}

function NotificationsCard() {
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
      </div>
    </Card>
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
    </Card>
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
        <dd dir="ltr" className="text-start font-mono">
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
      <Link to="/about" className={linkClass}>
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
      <Link to="/changelog" className={linkClass}>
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
