/**
 * The "Update available" row at the top of Settings. A routine update is quiet: this row, a dot
 * on Settings, the bell and the top bar's update button; never a banner over every screen. The
 * row offers Details (the release page), the next step (Install and restart on a computer, the
 * download page elsewhere) and Skip this version. Settings › Updates below shows every state.
 */
import { Download, ExternalLink, Loader2, RefreshCw, Sparkles } from "lucide-react";
import { installingUpdate, useAppUpdates, updateWaiting } from "../../state/appUpdates";
import { canInstallUpdates } from "../../lib/appUpdate";
import { openExternal } from "../../lib/desktop";
import { useTr } from "../../state/lang";

const ROW_CLASS =
  "flex items-center gap-3 rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-accent)_35%,transparent)] bg-[var(--color-accent-soft)] px-4 py-2 text-sm max-sm:flex-wrap max-sm:gap-y-1";
const PRIMARY =
  "inline-flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--color-accent)] px-2.5 py-1 text-xs font-medium text-[var(--color-accent)] disabled:opacity-60";
const QUIET = "inline-flex shrink-0 items-center gap-1.5 rounded px-2 py-1 text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]";

/** The GitHub page of one release. */
export function releasePageUrl(version: string): string {
  return `https://github.com/phantomptr/ps4upload/releases/tag/v${version.replace(/^v/, "")}`;
}

export function UpdateRow() {
  const tr = useTr();
  const state = useAppUpdates();
  const version = updateWaiting(state);
  if (!version) return null;
  const { install, installNow, skipVersion, armed } = state;
  const installing = installingUpdate(install);
  const failed = install.state === "failed";
  const canInstall = canInstallUpdates();
  const percent = install.state === "downloading" ? install.percent : null;

  return (
    <div data-testid="settings-update-row" className={ROW_CLASS}>
      <Sparkles size={15} aria-hidden className="shrink-0 text-[var(--color-accent)]" />
      <span className="min-w-0 flex-1 truncate max-sm:basis-[calc(100%-2.5rem)] max-sm:whitespace-normal">
        <span className="font-medium">
          {failed ? tr("update_install_failed_title") : install.state === "restarting" ? tr("update_toast_ready", { version }) : tr("update_toast_title")}
        </span>
        <span className="text-[var(--color-muted)]" dir="ltr">
          {" "}
          — v{version}
        </span>
        {install.state === "busy" && <span className="text-[var(--color-muted)]"> · {tr("update_install_restart_hint")}</span>}
        {armed === version && install.state === "idle" && (
          <span className="text-[var(--color-muted)]" data-testid="update-on-quit"> · {tr("update_install_on_quit_armed", { version })}</span>
        )}
      </span>
      <button type="button" className={QUIET} onClick={() => void openExternal(releasePageUrl(version))}>
        {tr("update_toast_details")}
      </button>
      {canInstall ? (
        <button type="button" disabled={installing} onClick={() => void installNow()} className={PRIMARY}>
          {installing ? <Loader2 size={13} className="animate-spin" aria-hidden /> : failed ? <RefreshCw size={13} aria-hidden /> : <Download size={13} aria-hidden />}
          {install.state === "downloading"
            ? percent === null
              ? tr("update_downloading")
              : tr("update_downloading_pct", { percent })
            : failed
              ? tr("update_try_again")
              : tr("update_install_restart")}
        </button>
      ) : (
        <button type="button" onClick={() => void openExternal(releasePageUrl(version))} className={PRIMARY}>
          <ExternalLink size={13} aria-hidden />
          {tr("update_download_page")}
        </button>
      )}
      {!installing && (
        <button type="button" onClick={skipVersion} className={QUIET} data-testid="update-skip">
          {tr("update_skip_version")}
        </button>
      )}
    </div>
  );
}
