import { useState } from "react";
import { FileArchive, FolderOpen, Loader2 } from "lucide-react";
import { createBugReport, type BugReport as Report } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { appLogForReport, logAction } from "../lib/appLog";
import { isDesktopApp, openExternal, showInFolder } from "../lib/desktop";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export const ISSUES_URL = "https://github.com/phantomptr/ps4upload/issues";

export default function BugReport() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const [what, setWhat] = useState("");
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<Report | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [revealError, setRevealError] = useState(false);

  const create = async () => {
    setBusy(true);
    setError(null);
    setReport(null);
    setRevealError(false);
    logAction("bug report: create");
    try {
      setReport(
        await createBugReport({
          addr: ps4?.addr,
          whatHappened: what.trim() || undefined,
          appLog: appLogForReport(),
        }),
      );
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_bug_report")} description={tr("bug_report_intro")} />

      <Card title={tr("bug_what_happened")}>
        <textarea
          className="min-h-32 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] p-3 text-sm placeholder:text-[var(--color-muted)]"
          value={what}
          onChange={(e) => setWhat(e.target.value)}
          placeholder={tr("bug_what_placeholder")}
          maxLength={5000}
          dir="auto"
          aria-label={tr("bug_what_happened")}
        />
        <p className="mt-2 text-xs text-[var(--color-muted)]">
          {ps4 ? tr("bug_includes_console", { name: ps4.name || tr("ps4_default_name") }) : tr("bug_includes_no_console")}
        </p>
        <div className="mt-3">
          <Button variant="primary" onClick={() => void create()} disabled={busy}>
            {busy ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <FileArchive className="h-4 w-4" aria-hidden />
            )}
            {busy ? tr("bug_creating") : tr("bug_create")}
          </Button>
        </div>
        {error && (
          <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
      </Card>

      {report && (
        <Card title={tr("bug_report_ready")}>
          <div className="flex flex-col gap-3 text-sm">
            <p>
              <span className="font-mono break-all" dir="ltr">
                {report.name}
              </span>
              {report.bytes > 0 && <span className="text-[var(--color-muted)]"> · {formatBytes(report.bytes)}</span>}
            </p>
            <p className="font-mono text-xs break-all text-[var(--color-muted)]" dir="ltr">
              {report.path}
            </p>
            {isDesktopApp() && (
              <div>
                <Button
                  onClick={() =>
                    void showInFolder(report.path).catch(() => setRevealError(true))
                  }
                >
                  <FolderOpen className="h-4 w-4" aria-hidden />
                  {tr("show_in_folder")}
                </Button>
                {revealError && <p className="mt-1 text-[var(--color-bad)]">{tr("show_in_folder_failed")}</p>}
              </div>
            )}
            <p>{tr("bug_attach_note")}</p>
            <p>
              <a
                href={ISSUES_URL}
                target="_blank"
                rel="noreferrer"
                onClick={(e) => {
                  e.preventDefault();
                  void openExternal(ISSUES_URL);
                }}
                className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
              >
                {tr("bug_open_issues")}
              </a>
            </p>
            <p className="text-xs text-[var(--color-muted)]">{tr("bug_privacy_note")}</p>
          </div>
        </Card>
      )}
    </div>
  );
}
