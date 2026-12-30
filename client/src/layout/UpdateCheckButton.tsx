/**
 * The update button in the top bar (the app only; a browser tab updates with its engine). With
 * an update waiting it wears a ring and a dot and opens Settings, where the update row is. Else
 * it looks now and says the answer in a message: the newest version, or why it couldn't look.
 */
import { useNavigate } from "react-router";
import { ArrowUpCircle, CloudDownload } from "lucide-react";
import { updateWaitingVersion } from "../state/updateNoticeRuntime";
import { useUpdateStore } from "../state/update";
import { pushNotice } from "../state/toasts";
import { useTr, type Translator } from "../state/lang";
import { isDesktopApp } from "../lib/desktop";

/** Look for an update now and say the answer; with one waiting already, open Settings. */
export async function checkForUpdatesNow(tr: Translator, openSettings: () => void): Promise<void> {
  if (updateWaitingVersion(useUpdateStore.getState().phase)) {
    openSettings();
    return;
  }
  await useUpdateStore.getState().checkNow();
  const { phase } = useUpdateStore.getState();
  if (updateWaitingVersion(phase)) openSettings();
  else if (phase.kind === "up-to-date") pushNotice("success", tr("update_up_to_date_toast", { version: phase.result.current_version }));
  else if (phase.kind === "error") pushNotice("warn", tr("update_check_failed_toast", { message: phase.message }));
}

export function UpdateCheckButton() {
  const tr = useTr();
  const navigate = useNavigate();
  const waiting = useUpdateStore((s) => updateWaitingVersion(s.phase));
  const checking = useUpdateStore((s) => s.phase.kind === "checking");
  if (!isDesktopApp()) return null;
  const label = waiting
    ? tr("update_available_button", { version: waiting })
    : tr("update_check_button_title", { version: __APP_VERSION__ });
  const Icon = waiting ? ArrowUpCircle : CloudDownload;
  return (
    <button
      type="button"
      onClick={() => void checkForUpdatesNow(tr, () => navigate("/settings#updates"))}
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
