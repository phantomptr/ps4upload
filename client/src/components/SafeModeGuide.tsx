/**
 * Backup & Restore › If your PS4 won't start: Safe Mode, what to try in which order, the USB
 * drive a reinstall needs, and what to do after a reset. Text only.
 */
import { ExternalLink, LifeBuoy } from "lucide-react";
import { openExternal } from "../lib/desktop";
import { useTr } from "../state/lang";
import { Badge } from "./Badge";
import { Card } from "./Card";

const SONY_SAFE_MODE = "https://www.playstation.com/support/hardware/ps4-safe-mode/";

/** Safe Mode's options, cheapest first; the last two erase the PS4. */
const STEPS: readonly { key: string; erases?: boolean }[] = [
  { key: "cb_step_restart" },
  { key: "cb_step_defaults" },
  { key: "cb_step_rebuild" },
  { key: "cb_step_init", erases: true },
  { key: "cb_step_reinstall", erases: true },
];

export function SafeModeGuide() {
  const tr = useTr();
  const section = (title: string, body: React.ReactNode) => (
    <section className="flex flex-col gap-2">
      <h3 className="text-sm font-semibold">{title}</h3>
      {body}
    </section>
  );
  return (
    <Card title={tr("cb_guide_title")} icon={LifeBuoy}>
      <div className="flex flex-col gap-5 text-sm" data-testid="safe-mode-guide">
        {section(tr("cb_enter_title"), <p>{tr("cb_enter_steps")}</p>)}
        {section(
          tr("cb_steps_title"),
          <>
            <p className="text-xs text-[var(--color-muted)]">{tr("cb_steps_hint")}</p>
            <ol className="flex list-decimal flex-col gap-1.5 ps-5">
              {STEPS.map((s) => (
                <li key={s.key}>
                  <span className="me-2">{tr(s.key)}</span>
                  {s.erases && <Badge tone="warn">{tr("cb_erases")}</Badge>}
                </li>
              ))}
            </ol>
          </>,
        )}
        {section(
          tr("cb_usb_title"),
          <ul className="flex list-disc flex-col gap-1 ps-5">
            {["cb_usb_format", "cb_usb_folders", "cb_usb_file", "cb_usb_refused"].map((k) => (
              <li key={k}>{tr(k)}</li>
            ))}
          </ul>,
        )}
        {section(
          tr("cb_after_title"),
          <ul className="flex list-disc flex-col gap-1 ps-5">
            {["cb_after_offline", "cb_after_user", "cb_after_jailbreak"].map((k) => (
              <li key={k}>{tr(k)}</li>
            ))}
          </ul>,
        )}
        <button
          type="button"
          onClick={() => void openExternal(SONY_SAFE_MODE)}
          className="inline-flex items-center gap-1 self-start font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          {tr("cb_sony_link")}
          <ExternalLink className="h-3.5 w-3.5" aria-hidden />
        </button>
      </div>
    </Card>
  );
}
