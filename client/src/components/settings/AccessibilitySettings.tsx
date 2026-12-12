import { Type, Vibrate, Waves } from "lucide-react";
import { SegmentedControl } from "../SegmentedControl";
import { Toggle } from "../Toggle";
import { MOTION_MODES, transparencyReduced, useAccessibility, type MotionMode } from "../../state/accessibility";
import { hapticsPossible } from "../../lib/haptics";
import { useTr } from "../../state/lang";

/** Settings › Accessibility: motion, glass, contrast, a reading font and spoken job results. */
export function AccessibilitySettings() {
  const tr = useTr();
  const a = useAccessibility();
  return (
      <div className="grid gap-5">
        <div className="grid gap-1.5" data-testid="a11y-motion">
          <p className="flex items-center gap-2 text-sm font-medium">
            <Waves size={14} className="text-[var(--color-muted)]" aria-hidden />
            {tr("a11y_motion")}
          </p>
          <SegmentedControl
            className="self-start justify-self-start"
            ariaLabel={tr("a11y_motion")}
            value={a.motion}
            onChange={(v) => a.set({ motion: v as MotionMode })}
            segments={MOTION_MODES.map((m) => ({ value: m, label: tr(`a11y_motion_${m}`) }))}
          />
          <p className="text-xs text-[var(--color-muted)]">{tr("a11y_motion_hint")}</p>
        </div>
        <div className="border-t border-[var(--color-border)]" />
        <Toggle
          checked={transparencyReduced(a.transparency)}
          onChange={(on) => a.set({ transparency: on ? "reduced" : "full" })}
          label={tr("a11y_transparency")}
          hint={tr("a11y_transparency_hint")}
          testId="a11y-transparency"
        />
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
          label={
            <span className="inline-flex items-center gap-1.5">
              <Type size={14} className="text-[var(--color-muted)]" aria-hidden />
              {tr("a11y_dyslexia")}
            </span>
          }
          hint={tr("a11y_dyslexia_hint")}
        />
        <Toggle
          checked={a.announce}
          onChange={(on) => a.set({ announce: on })}
          label={tr("a11y_announce")}
          hint={tr("a11y_announce_hint")}
        />
        {/* Only where the app can vibrate (an Android phone or tablet). */}
        {hapticsPossible() && (
          <Toggle
            checked={a.haptics}
            onChange={(on) => a.set({ haptics: on })}
            label={
              <span className="inline-flex items-center gap-1.5">
                <Vibrate className="h-3.5 w-3.5 text-[var(--color-muted)]" aria-hidden />
                {tr("a11y_haptics")}
              </span>
            }
            hint={tr("a11y_haptics_hint")}
            testId="a11y-haptics"
          />
        )}
      </div>
  );
}
