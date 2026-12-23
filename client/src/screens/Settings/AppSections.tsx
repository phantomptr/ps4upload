/** The bodies of Settings' smaller sections (screens/Settings/index.tsx). */
import { useEffect, useState } from "react";
import { ALargeSmall, CheckCircle2, MonitorSmartphone, Moon, MoonStar, Sun, Sunrise, type LucideIcon } from "lucide-react";
import { getTransferSettings, setWakeForUploads } from "../../api/engine";
import { Select, Toggle } from "../../components";
import type { LanguageCode } from "../../i18n";
import { setSwitchMode, switchMode, type SwitchMode } from "../../lib/consoleRoutes";
import { LANGUAGES, useLangStore, useTr } from "../../state/lang";
import { UI_SCALE_STEPS, cleanStartFolder, useSettings, type ThemeChoice } from "../../state/settings";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

export function LanguagePicker() {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const setLang = useLangStore((s) => s.setLang);
  return (
    <Select
      value={lang}
      onChange={(e) => setLang(e.target.value as LanguageCode)}
      options={LANGUAGES.map((l) => ({ value: l.code, label: l.label }))}
      aria-label={tr("language")}
      className="max-w-sm"
    />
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

export function ThemePicker() {
  const tr = useTr();
  const theme = useSettings((s) => s.theme);
  const setSettings = useSettings((s) => s.set);
  return (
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
  );
}

export function TextSizePicker() {
  const tr = useTr();
  const uiScale = useSettings((s) => s.uiScale);
  const setSettings = useSettings((s) => s.set);
  return (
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
  );
}

/** Where switching to another PS4 lands (lib/consoleRoutes): kept on this device. */
export function ConsoleSwitchSetting() {
  const tr = useTr();
  const [mode, setMode] = useState<SwitchMode>(switchMode);
  return (
    <Select
      value={mode}
      onChange={(e) => {
        const next = e.target.value as SwitchMode;
        setSwitchMode(next);
        setMode(next);
      }}
      options={[
        { value: "stay", label: tr("settings_console_switch_stay") },
        { value: "last", label: tr("settings_console_switch_last") },
      ]}
      aria-label={tr("settings_console_switch")}
      className="max-w-sm"
      data-testid="console-switch-mode"
    />
  );
}

/** Wake this PS4 for a waiting upload: kept by the engine, for every app that uses it. */
export function WakeToggle({ addr }: { addr: string }) {
  const tr = useTr();
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    let gone = false;
    getTransferSettings({ quiet: true }, addr)
      .then((s) => {
        if (!gone) setOn(s.wakeForUploads);
      })
      .catch(() => {
        // No engine: nothing to set.
      });
    return () => {
      gone = true;
    };
  }, [addr]);
  const change = (next: boolean) => {
    setOn(next);
    setWakeForUploads(next, addr).then(
      (s) => setOn(s.wakeForUploads),
      () => setOn(!next),
    );
  };
  return (
    <Toggle checked={on === true} disabled={on === null} onChange={change} label={tr("upload_wake_label")} hint={tr("upload_wake_hint")} testId="wake-for-uploads" />
  );
}

/** The PS4 folder Files opens in: kept when it is a full path ("/data/pkg"), cleared when empty. */
export function StartFolder() {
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
    <>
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
    </>
  );
}
