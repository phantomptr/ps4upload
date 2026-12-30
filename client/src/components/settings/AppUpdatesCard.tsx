/**
 * Settings › Updates: how the update stands and every choice about it. The app's own update
 * (state/update.ts) on a computer or phone; in a browser, the engine's (state/webUpdate.ts).
 */
import { useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, Download, ExternalLink, FileText, Power, RefreshCw, Trash2 } from "lucide-react";
import { updateOpenLog, updateQuitForManualInstall } from "../../api/update";
import { ApkProgress, ApkUpdateStatus } from "../../layout/ApkUpdateStatus";
import { WebUpdateSteps } from "../../layout/WebUpdateRow";
import { useUpdateGuard } from "../../layout/useUpdateGuard";
import { isDesktopApp } from "../../lib/desktop";
import { formatBytes } from "../../lib/format";
import { isIOS, isMobile } from "../../lib/platform";
import { releasePageUrl } from "../../lib/releases";
import { openLink } from "../../lib/webLink";
import { apkUpdaterAvailable, useApkUpdateStore } from "../../state/apkUpdate";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";
import { failedInstall, useUpdateStore, type UpdatePhase } from "../../state/update";
import { useWebUpdateStore } from "../../state/webUpdate";
import { Button } from "../Button";
import { Card } from "../Card";
import { ReleaseNotesBody } from "../ReleaseNotes";
import { Spinner } from "../Spinner";
import { Toggle } from "../Toggle";
import { UpdateSourceLine, UpdateSourceSetting, useUpdateMirrors } from "./UpdateSource";

/** What's new: the updates as a card of its own. */
export function AppUpdatesCard() {
  const tr = useTr();
  return (
    <Card title={tr("update_title")}>
      <AppUpdates />
    </Card>
  );
}

export function AppUpdates() {
  return isDesktopApp() ? <UpdatesPanel /> : <WebPanel />;
}

/** In a browser: what the engine found, and how to update where it runs. */
function WebPanel() {
  const tr = useTr();
  const { update, state, load } = useWebUpdateStore();
  const autoCheck = useUpdateStore((s) => s.autoCheckEnabled);
  const setAutoCheck = useUpdateStore((s) => s.setAutoCheckEnabled);
  useEffect(() => {
    if (autoCheck) void load();
  }, [autoCheck, load]);
  const version = update?.current || __APP_VERSION__;
  const status =
    state === "checking"
      ? tr("checking")
      : state === "error"
        ? tr("update_failed")
        : !update
          ? tr("app_version_short", { version })
          : !update.latest
            ? tr("update_none")
            : update.newer
              ? tr("update_newer", { latest: update.latest, version })
              : tr("update_current", { version });
  return (
    <div className="flex flex-col gap-3">
      <p role="status" className={update?.newer ? "text-sm font-medium text-[var(--color-accent-bright)]" : "text-sm"}>
        {status}
      </p>
      {update?.newer && update.latest && (
        <>
          <WebUpdateSteps update={update} />
          <ReleaseNotes version={update.latest} notes={update.notes} pubDate="" />
        </>
      )}
      <Toggle checked={autoCheck} onChange={setAutoCheck} label={tr("update_autocheck_label")} />
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          loading={state === "checking"}
          leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />}
          onClick={() => void load(true)}
        >
          {tr("update_check")}
        </Button>
        {update?.newer && update.latest && (
          <Button
            size="sm"
            variant="ghost"
            leftIcon={<ExternalLink className="h-3.5 w-3.5" aria-hidden />}
            onClick={() => void openLink(releasePageUrl(update.latest ?? ""))}
          >
            {tr("update_open_release")}
          </Button>
        )}
      </div>
    </div>
  );
}

function ReleaseNotes({ version, notes, pubDate }: { version: string; notes: string; pubDate: string }) {
  const tr = useTr();
  if (!notes.trim()) return null;
  return (
    <div className="rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface)] p-3">
      <div className="mb-1 flex items-center justify-between text-xs text-[var(--color-muted)]">
        <span>{tr("whats_new_in", { version })}</span>
        {pubDate && <span className="font-mono">{pubDate.slice(0, 10)}</span>}
      </div>
      <div className="max-h-64 overflow-auto text-xs leading-relaxed text-[var(--color-text)]">
        <ReleaseNotesBody version={version} notes={notes} />
      </div>
    </div>
  );
}

function UpdatesPanel() {
  const { confirmInstall, guardDialog } = useUpdateGuard();
  const tr = useTr();
  const phase = useUpdateStore((s) => s.phase);
  const checkNow = useUpdateStore((s) => s.checkNow);
  const download = useUpdateStore((s) => s.download);
  const dismissDownload = useUpdateStore((s) => s.dismissDownload);
  const install = useUpdateStore((s) => s.install);
  const installing = useUpdateStore((s) => s.installing);
  const autoInstallEnabled = useUpdateStore((s) => s.autoInstallEnabled);
  const setAutoInstallEnabled = useUpdateStore((s) => s.setAutoInstallEnabled);
  const installOnQuitEnabled = useUpdateStore((s) => s.installOnQuitEnabled);
  const setInstallOnQuitEnabled = useUpdateStore((s) => s.setInstallOnQuitEnabled);
  const installOnQuitArmed = useUpdateStore((s) => s.installOnQuitArmed);
  const installFallback = useUpdateStore((s) => s.installFallback);
  const skippedVersion = useUpdateStore((s) => s.skippedVersion);
  const skipVersion = useUpdateStore((s) => s.skipVersion);
  const unskipVersion = useUpdateStore((s) => s.unskipVersion);
  const autoCheckEnabled = useUpdateStore((s) => s.autoCheckEnabled);
  const setAutoCheckEnabled = useUpdateStore((s) => s.setAutoCheckEnabled);
  const channel = useUpdateStore((s) => s.channel);
  const setChannel = useUpdateStore((s) => s.setChannel);
  const lastInstall = useUpdateStore((s) => s.lastInstall);
  const retryInstall = useUpdateStore((s) => s.retryInstall);
  const oldDownloads = useUpdateStore((s) => s.oldDownloads);
  const removeOldDownloads = useUpdateStore((s) => s.removeOldDownloads);
  // Mobile: the store's download() opens the APK URL (or the release
  // page) in the system browser instead of saving to ~/Downloads —
  // that flow can't work in Android's sandbox. Relabel the CTA so it
  // doesn't promise an in-app download, and show it even when the
  // manifest has no APK asset (the release page is always a target).
  const mobile = isMobile();

  const mirrors = useUpdateMirrors();
  const desktopSource = useUpdateStore((s) => s.downloadProgress?.source);
  const apkSource = useApkUpdateStore((s) => (s.step.kind === "downloading" ? s.step.source : undefined));

  const [busy, setBusy] = useState(false);

  const handleCheck = async () => {
    if (busy) return;
    setBusy(true);
    try {
      await checkNow();
    } finally {
      setBusy(false);
    }
  };

  // The updater's own log (updates/update.log): what the last installs did, for a report.
  const handleOpenLog = async () => {
    try {
      if (!(await updateOpenLog())) {
        pushNotice("info", tr("update_no_log"));
      }
    } catch (e) {
      pushNotice("warn", tr("update_open_log_failed", { message: e instanceof Error ? e.message : String(e) }));
    }
  };

  const handleDownload = async () => {
    if (busy) return;
    // Android installs (and so closes the app) right after; elsewhere a download ends nothing.
    if (apkInstall && !(await confirmInstall())) return;
    setBusy(true);
    try {
      await download();
    } finally {
      setBusy(false);
    }
  };

  const resultForNotes =
    phase.kind === "available" ||
    phase.kind === "downloading" ||
    phase.kind === "downloaded" ||
    phase.kind === "download-failed"
      ? phase.result
      : null;

  const canDownload =
    phase.kind === "available" || phase.kind === "download-failed";
  const hasPlatformBundle =
    resultForNotes?.download_url && resultForNotes.download_url.length > 0;
  // Android with the installer bridge: download and install inside the app.
  const apkInstall = mobile && !!hasPlatformBundle && apkUpdaterAvailable();

  // While it downloads, the place the bytes come from now: it can change on the way.
  const source =
    "result" in phase
      ? ((phase.kind === "downloading" ? (mobile ? apkSource : desktopSource) : undefined) ?? phase.result.source)
      : undefined;

  // The last install failed: say why, and offer it again or the download page. "Try
  // again" only while that version is the one on offer.
  const failed = lastInstall && !lastInstall.installed ? lastInstall : null;
  const canRetry = failedInstall({ lastInstall }, resultForNotes?.latest_version) != null;
  /** Pressed here: a skipped version is wanted after all (a skipped one is never installed). */
  const installNow = async (how: () => Promise<void>) => {
    if (!(await confirmInstall())) return;
    if (skippedVersion && skippedVersion === resultForNotes?.latest_version) unskipVersion();
    await how();
  };

  return (
    <div className="flex flex-col gap-3">
      {guardDialog}
      <StatusRow phase={phase} />
      <UpdateSourceLine mirrors={mirrors} source={source} prerelease={channel === "prerelease"} />
      {phase.kind === "downloading" && !mobile && <UpdateDownloadProgressRow />}
      {failed && (
        <div className="rounded-[var(--radius-card)] border border-[var(--color-warn)] bg-[var(--color-surface)] p-3 text-xs">
          <div className="mb-1 font-medium text-[var(--color-warn)]">
            {tr("update_install_failed_title")}
          </div>
          <div className="text-[var(--color-muted)]">
            {tr("update_install_failed_body", { version: failed.version })}
          </div>
          {failed.message && (
            <div className="mt-1 break-words font-mono text-[var(--color-text)]">
              {tr("update_install_failed_reason", { message: failed.message })}
            </div>
          )}
          <div className="mt-2 flex flex-wrap items-center gap-2">
            {canRetry && (
              <button
                type="button"
                disabled={installing || phase.kind === "downloading"}
                onClick={() => void installNow(retryInstall)}
                className="inline-flex items-center gap-1.5 rounded-[var(--radius-card)] bg-[image:var(--accent-fill)] px-3 py-1.5 text-xs font-medium text-[var(--color-accent-contrast)] disabled:opacity-60 max-md:min-h-11"
              >
                {installing || phase.kind === "downloading" ? (
                  <Spinner size={12} tone="inherit" />
                ) : (
                  <RefreshCw size={12} />
                )}
                {tr("update_try_again")}
              </button>
            )}
            <button
              type="button"
              onClick={() => void openLink(releasePageUrl(failed.version))}
              className="inline-flex items-center gap-1.5 rounded-[var(--radius-card)] border border-[var(--color-border)] px-3 py-1.5 text-xs hover:bg-[var(--color-surface-3)] max-md:min-h-11"
            >
              <ExternalLink size={12} />
              {tr("update_download_page")}
            </button>
            {!mobile && (
              <button
                type="button"
                data-testid="update-quit-manual"
                onClick={() => void updateQuitForManualInstall()}
                className="inline-flex items-center gap-1.5 rounded-[var(--radius-card)] border border-[var(--color-border)] px-3 py-1.5 text-xs"
              >
                <Power size={12} />
                {tr("update_quit_app")}
              </button>
            )}
          </div>
          {!mobile && (
            <div className="mt-2 text-xs text-[var(--color-muted)]">
              {tr("update_manual_hint")}
            </div>
          )}
        </div>
      )}
      {!mobile && oldDownloads > 0 && (
        <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--color-muted)]">
          <span>
            {tr("update_old_downloads", { count: oldDownloads })}
          </span>
          <button
            type="button"
            onClick={() => void removeOldDownloads()}
            className="inline-flex items-center gap-1.5 rounded-[var(--radius-card)] border border-[var(--color-border)] px-2.5 py-1 text-xs hover:bg-[var(--color-surface-3)] max-md:min-h-11"
          >
            <Trash2 size={12} />
            {tr("update_old_downloads_remove")}
          </button>
        </div>
      )}
      {apkInstall && resultForNotes && (
        <ApkUpdateStatus result={resultForNotes} failed={phase.kind === "download-failed"} />
      )}
      {resultForNotes && (
        <ReleaseNotes
          version={resultForNotes.latest_version}
          notes={resultForNotes.notes}
          pubDate={resultForNotes.pub_date}
        />
      )}
      {phase.kind === "downloaded" && (
        <div className="rounded-[var(--radius-card)] border border-[var(--color-good)] bg-[var(--color-surface)] p-3 text-xs">
          <div className="mb-1 font-medium text-[var(--color-good)]">
            {tr("update_downloaded_title")}
          </div>
          <div className="mb-2 font-mono text-[var(--color-text)]">
            {phase.download.path}
          </div>
          {phase.download.can_install && canRetry ? null : phase.download.can_install ? (
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                disabled={installing}
                onClick={() => void installNow(install)}
                className="inline-flex items-center gap-1.5 rounded-[var(--radius-card)] bg-[image:var(--accent-fill)] px-3 py-1.5 text-xs font-medium text-[var(--color-accent-contrast)] disabled:opacity-60 max-md:min-h-11"
              >
                {installing ? <Spinner size={12} tone="inherit" /> : <RefreshCw size={12} />}
                {tr("update_install_restart")}
              </button>
              <span className="text-[var(--color-muted)]">
                {phase.download.needs_password
                  ? tr("update_install_password_hint")
                  : tr("update_install_restart_hint")}
              </span>
              {installOnQuitArmed && (
                <span className="w-full text-[var(--color-muted)]">
                  {tr("update_install_on_quit_armed", { version: phase.result.latest_version })}
                </span>
              )}
            </div>
          ) : (
          <>
          {installFallback && (
            <div className="mb-2 text-[var(--color-warn)]">
              {installFallback === "pkexec-cancelled"
                ? tr("update_pkexec_cancelled")
                : installFallback === "pkexec-unavailable"
                  ? tr("update_pkexec_unavailable")
                  : tr("update_pkexec_failed", { message: installFallback })}
            </div>
          )}
          <ol className="list-inside list-decimal space-y-0.5 text-[var(--color-muted)]">
            <li>{tr("update_step_quit")}</li>
            {phase.download.install_command ? (
              <li>
                {tr("update_step_run_command")}
                <span className="mt-1 flex items-start gap-2">
                  <code className="min-w-0 flex-1 break-all rounded bg-[var(--color-surface-3)] px-2 py-1 font-mono text-[var(--color-text)]">
                    {phase.download.install_command}
                  </code>
                  <button
                    type="button"
                    className="shrink-0 underline-offset-2 hover:underline"
                    onClick={() => void navigator.clipboard.writeText(phase.download.install_command ?? "").catch(() => {})}
                  >
                    {tr("mcp_copy")}
                  </button>
                </span>
              </li>
            ) : (
              <li>{pickInstallHint(phase.download.path, tr)}</li>
            )}
            <li>
              {tr("update_step_launch")}
            </li>
          </ol>
          </>
          )}
          <button
            type="button"
            onClick={dismissDownload}
            className="mt-2 text-xs underline-offset-2 hover:underline"
          >
            {tr("dismiss")}
          </button>
        </div>
      )}
      {/* Install by itself: desktop copies that can (the switch does nothing elsewhere, so it is
          not shown on a phone). It waits for transfers to finish before restarting. */}
      {!mobile && isDesktopApp() && (
        <Toggle
          checked={autoInstallEnabled}
          onChange={(checked) => setAutoInstallEnabled(checked)}
          label={tr("update_autoinstall_label")}
          hint={tr("update_autoinstall_hint_v2")}
        />
      )}
      {!mobile && isDesktopApp() && (
        <Toggle
          checked={installOnQuitEnabled}
          onChange={(checked) => setInstallOnQuitEnabled(checked)}
          label={tr("update_install_on_quit_label")}
          hint={tr("update_install_on_quit_hint_v2")}
        />
      )}
      {/* Auto-check preference (default on). When off, the launch check is
          skipped entirely — the user drives updates from the button below. */}
      <Toggle
        checked={autoCheckEnabled}
        onChange={(checked) => setAutoCheckEnabled(checked)}
        label={tr("update_autocheck_label")}
        hint={tr("update_autocheck_hint")}
      />
      {/* Channel. Every release is published as a pre-release and promoted by
          hand once it has been checked on real hardware, so the stable channel
          means "someone signed this off" rather than merely "newest". Opting
          into pre-releases is deliberate and persists across restarts. */}
      <Toggle
        checked={channel === "prerelease"}
        onChange={(checked) => setChannel(checked ? "prerelease" : "stable")}
        label={tr("update_channel_prerelease_label")}
        hint={tr("update_channel_prerelease_hint")}
      />
      <UpdateSourceSetting mirrors={mirrors} prerelease={channel === "prerelease"} />
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          onClick={handleCheck}
          disabled={busy || phase.kind === "downloading"}
          className="inline-flex items-center gap-1.5 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 py-1.5 text-xs hover:bg-[var(--color-surface-3)] disabled:opacity-50 max-md:min-h-11 max-md:px-4"
        >
          <RefreshCw size={12} className={busy ? "animate-spin" : ""} />
          {tr("update_check")}
        </button>
        {!mobile && isDesktopApp() && (
          <button
            type="button"
            onClick={() => void handleOpenLog()}
            className="inline-flex items-center gap-1.5 rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 py-1.5 text-xs hover:bg-[var(--color-surface-3)] max-md:min-h-11 max-md:px-4"
          >
            <FileText size={12} />
            {tr("update_open_log")}
          </button>
        )}
        {canDownload && mobile && (
          <button
            type="button"
            onClick={handleDownload}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-full bg-[image:var(--accent-fill)] px-3.5 py-1.5 text-xs font-semibold text-[var(--color-accent-contrast)] shadow-[var(--accent-glow)] hover:brightness-105 disabled:opacity-50"
          >
            {apkInstall ? <Download size={12} /> : <ExternalLink size={12} />}
            {apkInstall
              ? tr("update_apk_install_button", { version: resultForNotes?.latest_version ?? "" })
              : hasPlatformBundle
              ? isIOS()
                ? tr("update_open_ipa_button", { version: resultForNotes?.latest_version ?? "" })
                : tr("update_open_apk_button", { version: resultForNotes?.latest_version ?? "" })
              : tr("update_open_release")}
          </button>
        )}
        {canDownload && !mobile && hasPlatformBundle && (
          <button
            type="button"
            onClick={handleDownload}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-full bg-[image:var(--accent-fill)] px-3.5 py-1.5 text-xs font-semibold text-[var(--color-accent-contrast)] shadow-[var(--accent-glow)] hover:brightness-105 disabled:opacity-50"
          >
            <Download size={12} />
            {tr("update_download_button", { version: resultForNotes?.latest_version ?? "" })}
          </button>
        )}
        {phase.kind === "download-failed" && !mobile && (
          <Button
            size="sm"
            leftIcon={<ExternalLink className="h-3.5 w-3.5" aria-hidden />}
            onClick={() => void openLink(releasePageUrl(phase.result.latest_version))}
          >
            {tr("update_download_page")}
          </Button>
        )}
        {canDownload &&
          resultForNotes &&
          (skippedVersion === resultForNotes.latest_version ? (
            <span className="inline-flex items-center gap-2 text-xs text-[var(--color-muted)]">
              {tr("update_skipped_line", { version: resultForNotes.latest_version })}
              <button
                type="button"
                onClick={unskipVersion}
                className="underline-offset-2 hover:underline"
              >
                {tr("update_unskip")}
              </button>
            </span>
          ) : (
            <button
              type="button"
              onClick={skipVersion}
              className="text-xs text-[var(--color-muted)] underline-offset-2 hover:text-[var(--color-text)] hover:underline max-md:min-h-11"
            >
              {tr("update_skip_version")}
            </button>
          ))}
        {canDownload && !mobile && !hasPlatformBundle && (
          <span className="text-xs text-[var(--color-muted)]">
            {tr("update_no_platform_bundle")}
          </span>
        )}
      </div>
    </div>
  );
}

function pickInstallHint(
  downloadPath: string,
  tr: (key: string) => string,
): string {
  const lower = downloadPath.toLowerCase();
  if (lower.endsWith(".dmg")) {
    return tr("install_hint_dmg");
  }
  if (lower.endsWith("-setup.exe")) {
    return tr("install_hint_setup_exe");
  }
  if (lower.endsWith(".zip")) {
    return tr("install_hint_zip");
  }
  return tr("install_hint_generic");
}

function UpdateDownloadProgressRow() {
  const tr = useTr();
  const progress = useUpdateStore((s) => s.downloadProgress);
  const cancelDownload = useUpdateStore((s) => s.cancelDownload);
  const received = progress?.received ?? 0;
  const total = progress?.total ?? 0;
  return (
    <div className="flex flex-col gap-1 text-xs">
      <ApkProgress received={received} total={total} />
      <div className="flex flex-wrap items-center gap-3 text-[var(--color-muted)]">
        {received > 0 && (
          <span>
            {total > 0
              ? tr("update_download_size", { received: formatBytes(received), total: formatBytes(total) })
              : formatBytes(received)}
          </span>
        )}
        <button
          type="button"
          onClick={() => void cancelDownload()}
          className="underline-offset-2 hover:text-[var(--color-text)] hover:underline max-md:min-h-11"
        >
          {tr("update_download_cancel")}
        </button>
      </div>
    </div>
  );
}

function StatusRow({ phase }: { phase: UpdatePhase }) {
  const tr = useTr();
  if (phase.kind === "idle") {
    return (
      <div className="text-xs text-[var(--color-muted)]">
        {tr("update_idle")}
      </div>
    );
  }
  if (phase.kind === "checking") {
    return (
      <div className="inline-flex items-center gap-2 text-xs text-[var(--color-muted)]">
        <Spinner size={12} />
        {tr("checking")}
      </div>
    );
  }
  if (phase.kind === "error") {
    return (
      <div className="inline-flex items-start gap-2 text-xs text-[var(--color-bad)]">
        <AlertTriangle size={12} className="mt-0.5 shrink-0" />
        <span>
          {tr("update_check_error", { message: phase.message })}
        </span>
      </div>
    );
  }
  if (phase.kind === "up-to-date") {
    return (
      <div className="inline-flex items-center gap-2 text-xs text-[var(--color-good)]">
        <CheckCircle2 size={12} />
        {tr("update_current", { version: phase.result.current_version })}
      </div>
    );
  }
  if (phase.kind === "available") {
    return (
      <div className="inline-flex items-center gap-2 text-xs text-[var(--color-accent)]">
        <Download size={12} />
        {tr("update_newer", {
            latest: phase.result.latest_version,
            version: phase.result.current_version,
          })}
      </div>
    );
  }
  if (phase.kind === "downloading") {
    return (
      <div className="inline-flex items-center gap-2 text-xs text-[var(--color-accent)]">
        <Spinner size={12} tone="accent" />
        {tr("update_downloading")}
      </div>
    );
  }
  if (phase.kind === "downloaded") {
    return (
      <div className="inline-flex items-center gap-2 text-xs text-[var(--color-good)]">
        <CheckCircle2 size={12} />
        {tr("update_toast_ready", { version: phase.result.latest_version })}
      </div>
    );
  }
  // download-failed
  return (
    <div className="inline-flex items-start gap-2 text-xs text-[var(--color-bad)]">
      <AlertTriangle size={12} className="mt-0.5 shrink-0" />
      <span>
        {tr("update_download_error", { message: phase.message })}
      </span>
    </div>
  );
}
