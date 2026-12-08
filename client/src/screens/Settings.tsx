import { Link } from "react-router";
import { Activity, Bug, CircleHelp, Heart, Info, Sparkles } from "lucide-react";
import { Card, PageHeader } from "../components/Card";
import { useEngineVersion } from "../lib/useEngineVersion";
import { LANGUAGES, useLangStore, useTr } from "../state/lang";
import { useSettings } from "../state/settings";
import type { LanguageCode } from "../i18n";

export default function Settings() {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const setLang = useLangStore((s) => s.setLang);
  const engine = useEngineVersion(15000);
  const toasts = useSettings((s) => s.toasts);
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
