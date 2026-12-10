import { useEffect, useState } from "react";
import { Download, ExternalLink, RefreshCw } from "lucide-react";
import { Button } from "../Button";
import { Card } from "../Card";
import { Toggle } from "../Toggle";
import { androidUpdater } from "../../lib/apkUpdate";
import { canInstallUpdates } from "../../lib/appUpdate";
import { isDesktopApp, openExternal } from "../../lib/desktop";
import { isPhoneApp } from "../../lib/pickedFiles";
import { releaseDownload, releasePage, type MobileUpdatePlatform } from "../../lib/update";
import { installingUpdate, useAppUpdates } from "../../state/appUpdates";
import { useTr } from "../../state/lang";

const DOCKER_UPDATE_COMMANDS = "docker compose pull\ndocker compose up -d";

export function AppUpdatesCard() {
  const tr = useTr();
  const { autoCheck, check, install, channel, setChannel, setAutoCheck, checkNow, installNow, installOnQuit, setInstallOnQuit, skipped, unskipVersion } =
    useAppUpdates();
  const [platform, setPlatform] = useState<MobileUpdatePlatform>();
  const [linkFailed, setLinkFailed] = useState(false);
  const desktopInstall = canInstallUpdates();
  const web = !isDesktopApp();
  const installing = installingUpdate(install);
  const checking = check.state === "checking";
  const result = check.state === "done" ? check.result : null;
  const version = result?.current || __APP_VERSION__;
  useEffect(() => { void checkNow(); }, [checkNow]);
  useEffect(() => {
    if (isPhoneApp()) {
      void import("@tauri-apps/api/core")
        .then(({ invoke }) => invoke<MobileUpdatePlatform>("app_update_platform"))
        .then(setPlatform)
        .catch(() => {});
    }
  }, []);

  const mobileDownload = result?.latest && platform ? releaseDownload(result.latest, platform, result.assets ?? []) : null;
  const androidInstall = Boolean(mobileDownload && platform !== "ios" && androidUpdater());
  const canInstall = desktopInstall || androidInstall;
  const open = (url: string) => {
    setLinkFailed(false);
    void openExternal(url).catch(() => setLinkFailed(true));
  };

  const status = check.state === "idle"
    ? tr("app_version_short", { version })
    : checking
    ? tr("checking")
    : check.state === "error"
      ? tr("update_failed")
      : !result?.latest
        ? tr("update_none")
        : result.newer
          ? tr("update_newer", { latest: result.latest, version })
          : tr("update_current", { version });

  const installMessage = () => {
    switch (install.state) {
      case "checking": return tr("checking");
      case "downloading":
        return install.percent === null ? tr("update_downloading") : `${tr("update_downloading")} ${install.percent}%`;
      case "restarting": return tr("update_restarting");
      case "none": return tr("update_install_unavailable");
      case "failed": return tr("update_install_failed");
      case "busy": return tr("update_install_restart_hint");
      case "android-permission": return tr("update_apk_needs_permission");
      case "android-signature": return tr("update_apk_signed_differently");
      case "android-confirm": return tr("update_apk_confirm");
      case "idle": return null;
    }
  };
  const progress = installMessage();

  return (
    <Card
      title={tr("update_title")}
      actions={
        <Button
          onClick={() => void checkNow(true)}
          disabled={installing}
          loading={checking}
          leftIcon={<RefreshCw className="h-4 w-4" aria-hidden />}
        >
          {tr("update_check")}
        </Button>
      }
    >
      <p role="status" className={result?.newer ? "text-sm font-medium text-[var(--color-accent-bright)]" : "text-sm"}>
        {status}
      </p>
      {skipped && (!result || result.latest === skipped) && (
        <p className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-[var(--color-muted)]" data-testid="update-skipped">
          <span>{tr("update_skipped_line", { version: skipped })}</span>
          <button
            type="button"
            onClick={unskipVersion}
            className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
            data-testid="update-unskip"
          >
            {tr("update_unskip")}
          </button>
        </p>
      )}
      {result?.newer && (
        <div className="mt-3 flex flex-col gap-3">
          <div className="flex flex-wrap gap-2">
            {canInstall && (
              <Button
                variant="primary"
                onClick={() => void installNow()}
                loading={installing}
                leftIcon={<Download className="h-4 w-4" aria-hidden />}
              >
                {tr("update_install")}
              </Button>
            )}
            {mobileDownload && result.latest && (
              <Button variant={androidInstall ? "secondary" : "primary"} onClick={() => open(mobileDownload)} leftIcon={<Download className="h-4 w-4" aria-hidden />}>
                {tr(platform === "ios" ? "update_open_ipa_button" : "update_open_apk_button", { version: result.latest })}
              </Button>
            )}
            <Button
              variant={canInstall || mobileDownload ? undefined : "primary"}
              onClick={() => open(releasePage(result.url))}
              leftIcon={<ExternalLink className="h-4 w-4" aria-hidden />}
            >
              {tr("update_open_release")}
            </Button>
          </div>
          {progress && <p role="status" className="text-sm">{progress}</p>}
          {linkFailed && <p role="alert" className="text-sm text-[var(--color-bad)]">{tr("update_failed")}</p>}
          {web && !result.prerelease ? (
            <div className="text-sm text-[var(--color-muted)]">
              <p>{tr("web_update_how_docker")}</p>
              <pre className="mt-2 overflow-x-auto rounded-[var(--radius-field)] bg-[var(--color-surface-2)] p-3" dir="ltr">
                {DOCKER_UPDATE_COMMANDS}
              </pre>
            </div>
          ) : !androidInstall && (
            <p className="text-sm text-[var(--color-muted)]">{tr(desktopInstall ? "update_how_app" : "update_how")}</p>
          )}
        </div>
      )}
      <div className="mt-4 flex flex-col gap-3 border-t border-[var(--color-border)] pt-4">
        <Toggle checked={autoCheck} onChange={setAutoCheck} label={tr("update_autocheck_label")} />
        {canInstallUpdates() && (
          <Toggle
            checked={installOnQuit}
            onChange={setInstallOnQuit}
            label={tr("update_install_on_quit_label")}
            hint={tr("update_install_on_quit_hint")}
          />
        )}
        {!web && (
          <Toggle
            checked={channel === "prerelease"}
            disabled={installing}
            onChange={(enabled) => setChannel(enabled ? "prerelease" : "stable")}
            label={tr("update_channel_prerelease_label")}
            hint={tr("update_channel_prerelease_hint")}
          />
        )}
      </div>
    </Card>
  );
}
