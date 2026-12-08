import { useState } from "react";
import { Link } from "react-router";
import { Activity, Bug, CircleHelp, Heart, Info, Sparkles } from "lucide-react";
import { Card, PageHeader } from "../components/Card";
import { STORAGE_ITEMS } from "../layout/navItems";
import { useEngineVersion } from "../lib/useEngineVersion";
import { LANGUAGES, useLangStore, useTr } from "../state/lang";
import { THEME_CHOICES, cleanStartFolder, useSettings, type ThemeChoice } from "../state/settings";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";
import type { LanguageCode } from "../i18n";

export default function Settings() {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const setLang = useLangStore((s) => s.setLang);
  const engine = useEngineVersion(15000);
  const toasts = useSettings((s) => s.toasts);
  const theme = useSettings((s) => s.theme);
  const setSettings = useSettings((s) => s.set);

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_settings")} />

      <Card title={tr("language")}>
        <label className="flex max-w-sm flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("language_hint")}</span>
          <select
            className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
            value={lang}
            onChange={(e) => setLang(e.target.value as LanguageCode)}
          >
            {LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                {l.label}
              </option>
            ))}
          </select>
        </label>
      </Card>

      <Card title={tr("theme_title")}>
        <label className="flex max-w-sm flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("theme_hint")}</span>
          <select
            className={fieldClass}
            value={theme}
            onChange={(e) => setSettings({ theme: e.target.value as ThemeChoice })}
          >
            {THEME_CHOICES.map((c) => (
              <option key={c} value={c}>
                {tr(`theme_${c}`)}
              </option>
            ))}
          </select>
        </label>
      </Card>

      <StartFolderCard />

      <Card title={tr("notifications_title")}>
        <label className="flex items-start gap-3 text-sm">
          <input
            type="checkbox"
            className="mt-0.5 h-4 w-4 accent-[var(--color-accent)]"
            checked={toasts}
            onChange={(e) => setSettings({ toasts: e.target.checked })}
          />
          <span>
            {tr("notifications_toasts")}
            <span className="mt-0.5 block text-xs text-[var(--color-muted)]">{tr("notifications_toasts_hint")}</span>
          </span>
        </label>
      </Card>

      <Card title={tr("nav_activity")}>
        <p className="text-sm text-[var(--color-muted)]">{tr("activity_settings_hint")}</p>
        <Link
          to="/activity"
          className="mt-3 inline-flex items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Activity className="h-4 w-4" aria-hidden />
          {tr("open_activity")}
        </Link>
      </Card>

      <Card title={tr("storage_tools_title")}>
        <p className="text-sm text-[var(--color-muted)]">{tr("storage_tools_hint")}</p>
        <div className="mt-3 flex flex-col gap-2">
          {STORAGE_ITEMS.map((item) => {
            const Icon = item.icon;
            return (
              <Link
                key={item.to}
                to={item.to}
                className="inline-flex w-fit items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
              >
                <Icon className="h-4 w-4" aria-hidden />
                {tr(item.key)}
              </Link>
            );
          })}
        </div>
      </Card>

      <Card title={tr("nav_bug_report")}>
        <p className="text-sm text-[var(--color-muted)]">{tr("bug_report_settings_hint")}</p>
        <Link
          to="/bug-report"
          className="mt-3 inline-flex items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Bug className="h-4 w-4" aria-hidden />
          {tr("open_bug_report")}
        </Link>
      </Card>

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
        <Link
          to="/about"
          className="mt-3 flex w-fit items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Info className="h-4 w-4" aria-hidden />
          {tr("open_about")}
        </Link>
        <Link
          to="/thanks"
          className="mt-2 flex w-fit items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Heart className="h-4 w-4" aria-hidden />
          {tr("thanks_nav")}
        </Link>
        <Link
          to="/faq"
          className="mt-2 flex w-fit items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <CircleHelp className="h-4 w-4" aria-hidden />
          {tr("nav_faq")}
        </Link>
        <Link
          to="/changelog"
          className="mt-2 flex w-fit items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Sparkles className="h-4 w-4" aria-hidden />
          {tr("about_whats_new_link")}
        </Link>
      </Card>
    </div>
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
