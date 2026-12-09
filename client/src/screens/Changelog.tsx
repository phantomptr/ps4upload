import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Download, ExternalLink, Loader2, RefreshCw } from "lucide-react";
import changelog from "virtual:changelog";
import { checkForUpdate, type UpdateCheck } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ChangelogView } from "../components/ChangelogView";
import { HelpTabs } from "../components/HelpTabs";
import { canInstallUpdates, installUpdate, type InstallProgress } from "../lib/appUpdate";
import { parseChangelog } from "../lib/changelog";
import { openExternal } from "../lib/desktop";
import { releasePage } from "../lib/update";
import { useTr } from "../state/lang";

type Check = { state: "checking" } | { state: "done"; check: UpdateCheck } | { state: "error" };
type Install = { state: "idle" } | InstallProgress | { state: "none" } | { state: "failed" };

/** What's new: the CHANGELOG.md the app was built with, and whether a newer release is out (the
 *  engine asks GitHub). On a computer the app installs the update itself (lib/appUpdate.ts, signed
 *  files only); on a phone or in a browser it links to the release page. */
export default function Changelog() {
  const tr = useTr();
  const blocks = useMemo(() => parseChangelog(changelog), []);
  const [check, setCheck] = useState<Check>({ state: "checking" });
  const seq = useRef(0);
  const [install, setInstall] = useState<Install>({ state: "idle" });
  const canInstall = canInstallUpdates();
  const installing = install.state === "checking" || install.state === "downloading" || install.state === "restarting";

  const runInstall = useCallback(async () => {
    try {
      const result = await installUpdate(setInstall);
      if (result === "none") setInstall({ state: "none" });
    } catch {
      setInstall({ state: "failed" });
    }
  }, []);

  const run = useCallback(async (refresh: boolean) => {
    const mine = ++seq.current;
    setCheck({ state: "checking" });
    try {
      const c = await checkForUpdate(refresh);
      if (mine === seq.current) setCheck({ state: "done", check: c });
    } catch {
      if (mine === seq.current) setCheck({ state: "error" });
    }
  }, []);

  useEffect(() => {
    void run(false);
  }, [run]);

  const done = check.state === "done" ? check.check : null;
  const version = done?.current || __APP_VERSION__;
  const status =
    check.state === "checking"
      ? tr("checking")
      : check.state === "error"
        ? tr("update_failed")
        : !done?.latest
          ? tr("update_none")
          : done.newer
            ? tr("update_newer", { latest: done.latest, version })
            : tr("update_current", { version });

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("whats_new")} description={tr("changelog_intro")} />
      <HelpTabs />

      <Card
        title={tr("update_title")}
        actions={
          <Button onClick={() => void run(true)} disabled={check.state === "checking"}>
            {check.state === "checking" ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <RefreshCw className="h-4 w-4" aria-hidden />
            )}
            {tr("update_check")}
          </Button>
        }
      >
        <p
          role="status"
          className={
            done?.newer ? "text-sm font-medium text-[var(--color-accent-bright)]" : "text-sm"
          }
        >
          {status}
        </p>
        {done?.newer && (
          <>
            <div className="mt-3 flex flex-wrap gap-2">
              {canInstall && (
                <Button variant="primary" onClick={() => void runInstall()} disabled={installing}>
                  {installing ? (
                    <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                  ) : (
                    <Download className="h-4 w-4" aria-hidden />
                  )}
                  {tr("update_install")}
                </Button>
              )}
              <Button
                variant={canInstall ? undefined : "primary"}
                onClick={() => void openExternal(releasePage(done.url))}
              >
                <ExternalLink className="h-4 w-4" aria-hidden />
                {tr("update_open_release")}
              </Button>
            </div>
            {install.state !== "idle" && (
              <p
                role="status"
                className={
                  install.state === "failed"
                    ? "mt-3 text-sm text-[var(--color-bad)]"
                    : "mt-3 text-sm"
                }
              >
                {install.state === "checking"
                  ? tr("checking")
                  : install.state === "downloading"
                    ? install.percent === null
                      ? tr("update_downloading")
                      : `${tr("update_downloading")} ${install.percent}%`
                    : install.state === "restarting"
                      ? tr("update_restarting")
                      : install.state === "none"
                        ? tr("update_install_unavailable")
                        : tr("update_install_failed")}
              </p>
            )}
            <p className="mt-3 text-sm text-[var(--color-muted)]">
              {canInstall ? tr("update_how_app") : tr("update_how")}
            </p>
          </>
        )}
        <p className="mt-3 text-xs text-[var(--color-muted)]">{tr("update_test_versions")}</p>
      </Card>

      <Card>
        <ChangelogView blocks={blocks} />
      </Card>
    </div>
  );
}
