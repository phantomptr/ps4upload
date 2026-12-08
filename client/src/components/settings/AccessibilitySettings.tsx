import { Card } from "../Card";
import { Toggle } from "../Toggle";
import {
  MOTION_MODES,
  TRANSPARENCY_MODES,
  useAccessibility,
  type MotionMode,
  type TransparencyMode,
} from "../../state/accessibility";
import { useTr } from "../../state/lang";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** Settings › Accessibility: motion, contrast, glass, a reading font and spoken job results. */
export function AccessibilitySettings() {
  const tr = useTr();
  const a = useAccessibility();
  return (
    <Card title={tr("a11y_title")}>
      <div className="flex flex-col gap-4">
        <label className="flex max-w-sm flex-col gap-1 text-sm">
          <span>{tr("a11y_motion")}</span>
          <span className="text-xs text-[var(--color-muted)]">{tr("a11y_motion_hint")}</span>
          <select
            className={fieldClass}
            value={a.motion}
            data-testid="a11y-motion"
            onChange={(e) => a.set({ motion: e.target.value as MotionMode })}
          >
            {MOTION_MODES.map((m) => (
              <option key={m} value={m}>
                {tr(`a11y_motion_${m}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex max-w-sm flex-col gap-1 text-sm">
          <span>{tr("a11y_transparency")}</span>
          <span className="text-xs text-[var(--color-muted)]">{tr("a11y_transparency_hint")}</span>
          <select
            className={fieldClass}
            value={a.transparency}
            onChange={(e) => a.set({ transparency: e.target.value as TransparencyMode })}
          >
            {TRANSPARENCY_MODES.map((m) => (
              <option key={m} value={m}>
                {tr(`a11y_transparency_${m}`)}
              </option>
            ))}
          </select>
        </label>
        <Toggle
          checked={a.contrast === "high"}
          onChange={(on) => a.set({ contrast: on ? "high" : "normal" })}
          label={tr("a11y_contrast")}
          hint={tr("a11y_contrast_hint")}
          testId="a11y-contrast"
        />
        <Toggle
          checked={a.dyslexia}
          onChange={(on) => a.set({ dyslexia: on })}
          label={tr("a11y_dyslexia")}
          hint={tr("a11y_dyslexia_hint")}
        />
        <Toggle
          checked={a.announce}
          onChange={(on) => a.set({ announce: on })}
          label={tr("a11y_announce")}
          hint={tr("a11y_announce_hint")}
        />
        <p className="text-xs text-[var(--color-muted)]">{tr("a11y_size_note")}</p>
      </div>
    </Card>
  );
}
