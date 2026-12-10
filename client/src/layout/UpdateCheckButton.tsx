/**
 * The update button in the top bar (the app only; a browser tab updates with its engine). With
 * an update waiting it wears a ring and a dot and opens Settings, where the update row is. Else
 * it looks now and says the answer in a message: the newest version, or why it couldn't look.
 */
import { useNavigate } from "react-router";
import { ArrowUpCircle, CloudDownload } from "lucide-react";
import { useAppUpdates, updateWaiting } from "../state/appUpdates";
import { pushNotice } from "../state/toasts";
import { useTr, type Translator } from "../state/lang";
import { isDesktopApp } from "../lib/desktop";

/** Look for an update now and say the answer; with one waiting already, open Settings. */
export async function checkForUpdatesNow(tr: Translator, openSettings: () => void): Promise<void> {
  if (updateWaiting(useAppUpdates.getState())) {
    openSettings();
    return;
  }
  await useAppUpdates.getState().checkNow(true);
  const s = useAppUpdates.getState();
  if (updateWaiting(s)) openSettings();
  else if (s.check.state === "done") pushNotice("success", tr("update_up_to_date_toast", { version: s.check.result.current || __APP_VERSION__ }));
  else if (s.check.state === "error") pushNotice("warn", tr("update_failed"));
}

export function UpdateCheckButton() {
  const tr = useTr();
  const navigate = useNavigate();
  const waiting = useAppUpdates((s) => updateWaiting(s));
  const checking = useAppUpdates((s) => s.check.state === "checking");
  if (!isDesktopApp()) return null;
  const label = waiting
    ? tr("update_available_button", { version: waiting })
    : tr("update_check_button_title", { version: __APP_VERSION__ });
  const Icon = waiting ? ArrowUpCircle : CloudDownload;
  return (
    <button
      type="button"
      onClick={() => void checkForUpdatesNow(tr, () => navigate("/settings"))}
      disabled={checking}
      aria-label={label}
      title={label}
      data-testid="update-check-button"
      className={`icon-orb-button relative ${waiting ? "ring-2 ring-[color-mix(in_srgb,var(--color-accent)_55%,transparent)]" : ""}`}
    >
      <Icon size={18} aria-hidden className={`${checking ? "animate-spin" : ""} ${waiting ? "text-[var(--color-accent)]" : ""}`} />
      {waiting && <span aria-hidden className="absolute end-1.5 top-1.5 h-2.5 w-2.5 rounded-full bg-[var(--color-accent)]" />}
    </button>
  );
}
