import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ExternalLink, Loader2, RefreshCw } from "lucide-react";
import changelog from "virtual:changelog";
import { checkForUpdate, type UpdateCheck } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ChangelogView } from "../components/ChangelogView";
import { parseChangelog } from "../lib/changelog";
import { openExternal } from "../lib/desktop";
import { releasePage } from "../lib/update";
import { useTr } from "../state/lang";

type Check = { state: "checking" } | { state: "done"; check: UpdateCheck } | { state: "error" };

/** What's new: the CHANGELOG.md the app was built with, and whether a newer release is out (the
 *  engine asks GitHub; the app only links to the release page, it never installs anything). */
export default function Changelog() {
  const tr = useTr();
  const blocks = useMemo(() => parseChangelog(changelog), []);
  const [check, setCheck] = useState<Check>({ state: "checking" });
  const seq = useRef(0);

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
            <Button variant="primary" className="mt-3" onClick={() => void openExternal(releasePage(done.url))}>
              <ExternalLink className="h-4 w-4" aria-hidden />
              {tr("update_open_release")}
            </Button>
            <p className="mt-3 text-sm text-[var(--color-muted)]">{tr("update_how")}</p>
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
