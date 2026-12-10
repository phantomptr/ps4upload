import { useState } from "react";
import { Download, ExternalLink, RefreshCw, Sparkles } from "lucide-react";

import { ReleaseNotesDialog } from "../components/ReleaseNotes";
import { Spinner } from "../components/Spinner";
import { isDesktopApp } from "../lib/desktop";
import { isIOS, isMobile } from "../lib/platform";
import { releasePageUrl } from "../lib/releases";
import { helperIsNewer } from "../lib/updateNotice";
import { openLink } from "../lib/webLink";
import { apkUpdaterAvailable, progressPercent, useApkUpdateStore } from "../state/apkUpdate";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { useSelectedAddr } from "../state/selectedConsole";
import { failedInstall, useUpdateStore } from "../state/update";
import { useUpdateGuard } from "./useUpdateGuard";
import { WebUpdateRow } from "./WebUpdateRow";

/** The row at the top of Settings: wraps on a phone (the text takes its own line, in full). */
const ROW_CLASS =
  "flex items-center gap-3 rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-accent)_35%,transparent)] bg-[var(--color-accent-soft)] px-4 py-2 text-sm max-sm:flex-wrap max-sm:gap-y-1";

/** The update row for this copy: the app's own, or (a browser) the engine's. */
export function UpdateRow() {
  return isDesktopApp() ? <UpdateToast /> : <WebUpdateRow />;
}

/**
 * The "Update available" row at the top of Settings (desktop and phone app). A routine update is
 * quiet (lib/updateNotice): this row, a dot on Settings and the notification bell, never a banner
 * across every screen (layout/UpdateBanner is only for a failed install and a PS4 that runs a
 * newer helper). The update store checks by itself (AppShell's useUpdateChecks); this row
 * offers Details and the next step (download, install, try again) and stays through the whole
 * flow (downloading, downloaded, failed). Skip this version hides it and the dot; the Updates
 * section further down shows every state regardless.
 *
 * With no update found while the PS4 runs a newer helper than this app (another device sent it),
 * it says so, with Check for updates.
 */
function UpdateToast() {
  const tr = useTr();
  const [showNotes, setShowNotes] = useState(false);
  const phase = useUpdateStore((s) => s.phase);
  const download = useUpdateStore((s) => s.download);
  const downloadProgress = useUpdateStore((s) => s.downloadProgress);
  const cancelDownload = useUpdateStore((s) => s.cancelDownload);
  const install = useUpdateStore((s) => s.install);
  const installing = useUpdateStore((s) => s.installing);
  const skippedVersion = useUpdateStore((s) => s.skippedVersion);
  const skipVersion = useUpdateStore((s) => s.skipVersion);
  const installOnQuit = useUpdateStore((s) => s.installOnQuitArmed);
  const lastInstall = useUpdateStore((s) => s.lastInstall);
  const retryInstall = useUpdateStore((s) => s.retryInstall);
  const apkStep = useApkUpdateStore((s) => s.step);
  const { confirmInstall, guardDialog } = useUpdateGuard();
  const appVersion = __APP_VERSION__;
  const runtime = useConsoleRuntime(useSelectedAddr());
  const helperVersion = (runtime.light === "up" && runtime.status?.helperVersion) || null;
  const checkNow = useUpdateStore((s) => s.checkNow);

  // Surface every actionable update state — not just "available" — so the bar
  // doesn't vanish mid-flow (downloading), on completion (downloaded, which
  // needs an install step), or on failure (which the user should see + retry).
  const version =
    phase.kind === "available" ||
    phase.kind === "downloading" ||
    phase.kind === "downloaded" ||
    phase.kind === "download-failed"
      ? phase.result.latest_version
      : null;
  // Skipped (remembered across launches): only the Updates section still shows it.
  if (version == null || version === skippedVersion) {
    // Nothing to install, but the PS4 already runs a newer helper: this app is behind.
    if (!helperIsNewer(helperVersion, appVersion)) return null;
    return (
      <div data-testid="settings-update-row" className={ROW_CLASS}>
        <Sparkles size={15} className="shrink-0 text-[var(--color-accent)]" />
        <span className="min-w-0 flex-1 text-[var(--color-text)] max-sm:basis-[calc(100%-2.5rem)]">
          {tr("update_row_helper_newer", { helper: helperVersion ?? "", app: appVersion })}
        </span>
        <button
          type="button"
          disabled={phase.kind === "checking"}
          onClick={() => void checkNow()}
          className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--color-accent)] px-2.5 py-1 text-xs font-medium text-[var(--color-accent)] disabled:opacity-60"
        >
          {phase.kind === "checking" ? <Spinner size={14} /> : <RefreshCw size={13} />}
          {tr("update_check")}
        </button>
      </div>
    );
  }
  const notes = "result" in phase ? phase.result.notes : "";

  const downloading = phase.kind === "downloading";
  const downloaded = phase.kind === "downloaded";
  const failed = phase.kind === "download-failed";
  const canInstall = phase.kind === "downloaded" && !!phase.download.can_install;
  // The last install of this version failed (#611): not tried again by itself.
  const installFailed = failedInstall({ lastInstall }, version) != null;
  // Downloaded (often in the background) and armed for the quit: a quiet "ready" line with
  // Restart now, nothing to do otherwise.
  const ready = canInstall && installOnQuit && !installFailed;
  // Android with the installer bridge: one tap downloads and opens Android's dialog.
  const apkInstall =
    isMobile() && "result" in phase && !!phase.result.download_url && apkUpdaterAvailable();
  // Android refused after its dialog (Play Protect, a conflict, no space), or Install unknown
  // apps stayed off. `phase` is back to "available" by then, so this is the only place it shows.
  const apkFailed = apkInstall && apkStep.kind === "failed" && !downloading ? apkStep.message : null;
  const downloadPct =
    apkInstall && apkStep.kind === "downloading"
      ? progressPercent(apkStep.received, apkStep.total)
      : downloadProgress
        ? progressPercent(downloadProgress.received, downloadProgress.total)
        : null;

  return (
    // A phone has no room for this on one line: the text takes its own row, in full.
    <div data-testid="settings-update-row" className={ROW_CLASS}>
      <Sparkles size={15} className="shrink-0 text-[var(--color-accent)]" />
      <span className="min-w-0 flex-1 truncate max-sm:basis-[calc(100%-2.5rem)] max-sm:whitespace-normal">
        <span className="font-medium text-[var(--color-text)]">
          {ready
            ? tr("update_toast_ready", { version })
            : installFailed
              ? tr("update_install_failed_title")
              : downloaded
                ? tr("update_toast_downloaded")
                : apkFailed
                  ? tr("update_install_failed_title")
                : failed
                  ? tr("update_toast_failed")
                  : tr("update_toast_title")}
        </span>
        {!ready && <span className="text-[var(--color-muted)]"> — v{version}</span>}
        {downloaded && installOnQuit && !installFailed && (
          <span className="text-[var(--color-muted)]">
            {" · "}
            {tr("update_toast_installs_on_quit")}
          </span>
        )}
        {downloaded && !canInstall && (
          <span className="text-[var(--color-muted)]">
            {" · "}
            {tr("update_toast_downloaded_hint")}
          </span>
        )}
        {apkInstall && apkStep.kind === "needs-permission" && (
          <span className="text-[var(--color-muted)]">
            {" · "}
            {tr("update_apk_toast_permission")}
          </span>
        )}
        {apkInstall && apkStep.kind === "installing" && (
          <span className="text-[var(--color-muted)]">
            {" · "}
            {tr("update_apk_toast_confirm")}
          </span>
        )}
        {apkFailed && (
          <span className="text-[var(--color-bad)]" data-testid="update-toast-apk-failed">
            {" · "}
            {apkFailed}
          </span>
        )}
        {/* iPhone: Download only opens the file; nothing installs it from here. */}
        {isIOS() && !downloaded && (
          <span className="text-[var(--color-muted)]">
            {" · "}
            {tr("update_ios_toast_hint")}
          </span>
        )}
      </span>
      <button
        type="button"
        onClick={() => setShowNotes(true)}
        className="shrink-0 rounded px-2 py-1 text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]"
      >
        {tr("update_toast_details")}
      </button>
      {/* Download / Retry — hidden once downloaded (the install step lives in
          Settings). Disabled while a download is in flight. */}
      {installFailed && !downloading && (
        <>
          <button
            type="button"
            disabled={installing}
            onClick={() => void confirmInstall().then((go) => (go ? retryInstall() : undefined))}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--color-accent)] px-2.5 py-1 text-xs font-medium text-[var(--color-accent)] disabled:opacity-60"
          >
            {installing ? <Spinner size={14} /> : <RefreshCw size={13} />}
            {tr("update_try_again")}
          </button>
          <button
            type="button"
            onClick={() => void openLink(releasePageUrl(version))}
            className="inline-flex shrink-0 items-center gap-1.5 rounded px-2 py-1 text-xs text-[var(--color-muted)] hover:text-[var(--color-text)] max-sm:hidden"
          >
            <ExternalLink size={13} />
            {tr("update_download_page")}
          </button>
        </>
      )}
      {apkFailed && (
        <button
          type="button"
          onClick={() => void openLink(releasePageUrl(version))}
          className="inline-flex shrink-0 items-center gap-1.5 rounded px-2 py-1 text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]"
        >
          <ExternalLink size={13} />
          {tr("update_download_page")}
        </button>
      )}
      {!downloaded && !installFailed && (
        <button
          type="button"
          disabled={downloading}
          onClick={() => void (apkInstall ? confirmInstall() : Promise.resolve(true)).then((go) => (go ? download() : undefined))}
          className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--color-accent)] px-2.5 py-1 text-xs font-medium text-[var(--color-accent)] disabled:opacity-60"
        >
          {downloading ? (
            <Spinner size={14} />
          ) : (
            <Download size={13} />
          )}
          {downloading
            ? downloadPct != null
              ? tr("update_downloading_pct", { percent: downloadPct })
              : tr("update_toast_downloading")
            : failed
              ? tr("update_toast_retry")
              : apkInstall
                ? tr("update_apk_toast_install")
                : tr("update_toast_download")}
        </button>
      )}
      {downloading && !isMobile() && (
        <button
          type="button"
          onClick={() => void cancelDownload()}
          className="shrink-0 rounded px-2 py-1 text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]"
        >
          {tr("cancel")}
        </button>
      )}
      {canInstall && !installFailed && (
        <button
          type="button"
          disabled={installing}
          onClick={() => void confirmInstall().then((go) => (go ? install() : undefined))}
          className="inline-flex shrink-0 items-center gap-1.5 rounded-full border border-[var(--color-accent)] px-2.5 py-1 text-xs font-medium text-[var(--color-accent)] disabled:opacity-60"
        >
          {installing ? <Spinner size={14} /> : <RefreshCw size={13} />}
          {ready
            ? tr("update_restart_now")
            : tr("update_install_restart")}
        </button>
      )}
      {!downloading && !installing && (
        <button
          type="button"
          onClick={skipVersion}
          className="shrink-0 rounded px-2 py-1 text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]"
        >
          {tr("update_skip_version")}
        </button>
      )}
      {showNotes && (
        <ReleaseNotesDialog version={version} notes={notes} onClose={() => setShowNotes(false)} />
      )}
      {guardDialog}
    </div>
  );
}
