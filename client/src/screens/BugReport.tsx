import { useEffect, useRef, useState } from "react";
import { Download, ExternalLink, FileArchive, FolderOpen, ImagePlus, Loader2, MessageCircle, MessageSquare, Send, Share2, ShieldAlert, X } from "lucide-react";
import { DISCORD_URL, GITHUB_URL, SECURITY_REPORT_URL } from "../lib/support";

/** A name, not words to translate. */
const BUGS_CHANNEL = "Discord #ps4upload-bugs";

/** What the person was doing, as chips; the one picked leads the report's description. */
const DOING = [
  "bug_doing_connecting",
  "bug_doing_uploading",
  "bug_doing_installing",
  "bug_doing_browsing",
  "bug_doing_launching",
  "bug_doing_payloads",
  "bug_doing_other",
] as const;
import { Badge } from "../components/Badge";
import { BUG_DRAFT_KEY, draftJson, includedParts, parseDraft, shotProblem } from "../lib/bugDraft";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { bugReportFileUrl, createBugReport, type BugReport as Report } from "../api/engine";
import { canShareCaptures, shareCapture } from "../lib/captureShare";
import { deviceLine } from "../lib/deviceLine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { appLogForReport, logAction, REPORT_RANGES, type ReportRange } from "../lib/appLog";
import { canShowInFolder, isDesktopApp, showInFolder } from "../lib/desktop";
import { openLink } from "../lib/webLink";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { keepKeyboardShut } from "../lib/keepKeyboardShut";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export const ISSUES_URL = "https://github.com/phantomptr/ps4upload/issues";

export default function BugReport() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  // What the person wrote is kept as they type, so leaving the screen or closing the app loses
  // nothing; it goes once the report is made, or with Clear.
  const [doing, setDoing] = useState<string | null>(null);
  const [range, setRange] = useState<ReportRange>("br_range_1h");
  const [what, setWhatState] = useState(() => parseDraft(safeGetItem(BUG_DRAFT_KEY)));
  const setWhat = (v: string) => {
    setWhatState(v);
    safeSetItem(BUG_DRAFT_KEY, draftJson(v));
  };
  const [shots, setShots] = useState<Shot[]>([]);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<Report | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [revealError, setRevealError] = useState(false);
  // The Android app: the report lies in the app's own folder, so it is handed to another app.
  const [sharing, setSharing] = useState(false);
  const [shareError, setShareError] = useState<string | null>(null);
  const shareStop = useRef<AbortController | null>(null);
  useEffect(() => () => shareStop.current?.abort(), []);
  const shareOut = async (r: Report) => {
    const stop = new AbortController();
    shareStop.current?.abort();
    shareStop.current = stop;
    setSharing(true);
    setShareError(null);
    logAction("bug report: share from the phone");
    try {
      await shareCapture(bugReportFileUrl(r.name), r.name, () => undefined, stop.signal);
    } catch (e) {
      if (!stop.signal.aborted) setShareError(errorText(tr, e));
    } finally {
      if (!stop.signal.aborted) setSharing(false);
    }
  };
  /** A page in a browser: the report lies on the engine's computer, and the browser fetches it. */
  const browserDownload = (r: Report) => {
    logAction("bug report: download in the browser");
    const a = document.createElement("a");
    a.href = bugReportFileUrl(r.name);
    a.download = r.name;
    a.rel = "noopener";
    document.body.appendChild(a);
    a.click();
    a.remove();
  };
  const page = useRef<HTMLDivElement>(null);
  // Each time the page opens (a kept screen runs this again when it comes back).
  useEffect(() => (page.current ? keepKeyboardShut(page.current) : undefined), []);

  const create = async () => {
    setBusy(true);
    setError(null);
    setReport(null);
    setRevealError(false);
    setShareError(null);
    logAction("bug report: create");
    try {
      setReport(
        await createBugReport({
          addr: ps4?.addr,
          whatHappened:
            [doing ? `${tr("bug_doing")} ${tr(doing)}` : "", what.trim()].filter(Boolean).join("\n\n") || undefined,
          ...(() => {
            const sinceMs = Date.now() - (REPORT_RANGES.find((r) => r.key === range)?.ms ?? 3600_000);
            return { appLog: appLogForReport(sinceMs), sinceMs };
          })(),
          screenshots: shots.map((s) => ({ name: s.name, base64: s.base64 })),
          appVersion: __APP_VERSION__,
          device: deviceLine(),
        }),
      );
      setWhat("");
      setShots([]);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div ref={page} className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_bug_report")} description={tr("bug_report_intro")} help="logs" />

      <Card title={tr("bug_where_title")} icon={Send}>
        <div className="flex flex-wrap items-center gap-3">
          {/* The buttons go below when beside them the text would be a narrow column. */}
          <div className="flex min-w-0 flex-1 basis-96 flex-col gap-1 text-sm text-[var(--color-muted)]">
            <p>{tr("bug_where_body")}</p>
            <p>{tr("br_where_security_hint")}</p>
          </div>
          <div className="flex flex-wrap gap-2">
            <button type="button" className="chip min-h-9 gap-2 px-4 text-sm" onClick={() => void openLink(`${GITHUB_URL}/issues`)}>
              <ExternalLink size={14} aria-hidden />
              GitHub
            </button>
            <button type="button" className="chip min-h-9 gap-2 px-4 text-sm" onClick={() => void openLink(DISCORD_URL)}>
              <MessageCircle size={14} aria-hidden />
              <span dir="ltr">{BUGS_CHANNEL}</span>
            </button>
            <button type="button" className="chip min-h-9 gap-2 px-4 text-sm" onClick={() => void openLink(SECURITY_REPORT_URL)} data-testid="bug-security">
              <ShieldAlert size={14} aria-hidden />
              {tr("br_where_security")}
            </button>
          </div>
        </div>
      </Card>

      <Card title={tr("bug_what_happened")} icon={MessageSquare}>
        <h3 className="mb-2 text-sm font-medium">{tr("bug_doing")}</h3>
        <div role="group" aria-label={tr("bug_doing")} className="mb-4 flex flex-wrap gap-2" data-testid="bug-doing">
          {DOING.map((k) => (
            <button
              key={k}
              type="button"
              aria-pressed={doing === k}
              onClick={() => setDoing((d) => (d === k ? null : k))}
              className="chip min-h-9 px-4 text-sm"
            >
              {tr(k)}
            </button>
          ))}
        </div>
        <h3 className="mb-2 text-sm font-medium">{tr("br_range_title")}</h3>
        <div role="group" aria-label={tr("br_range_title")} className="mb-4 flex flex-wrap gap-2" data-testid="bug-range">
          {REPORT_RANGES.map((r) => (
            <button
              key={r.key}
              type="button"
              aria-pressed={range === r.key}
              onClick={() => setRange(r.key)}
              className="chip min-h-9 px-4 text-sm"
            >
              {tr(r.key)}
            </button>
          ))}
        </div>
        <textarea
          className="min-h-32 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] p-3 text-sm placeholder:text-[var(--color-muted)]"
          value={what}
          onChange={(e) => setWhat(e.target.value)}
          placeholder={tr("bug_what_placeholder")}
          maxLength={5000}
          dir="auto"
          aria-label={tr("bug_what_happened")}
        />
        <div className="mt-1 flex flex-wrap items-center justify-between gap-2 text-xs text-[var(--color-muted)]">
          <span>{what.trim() ? tr("bug_draft_saved") : ""}</span>
          {what && (
            <button type="button" className="underline" onClick={() => setWhat("")}>
              {tr("bug_draft_clear")}
            </button>
          )}
        </div>

        <h3 className="mt-4 text-sm font-medium">{tr("bug_shots_title")}</h3>
        <Screenshots shots={shots} setShots={setShots} />

        <h3 className="mt-4 text-sm font-medium">{tr("bug_included_title")}</h3>
        <ul className="mt-2 flex flex-wrap gap-1.5" data-testid="bug-included">
          {includedParts(!!ps4, shots.length).map((k) => (
            <li key={k}>
              <Badge tone="neutral" size="sm">
                {tr(k, { n: shots.length })}
              </Badge>
            </li>
          ))}
        </ul>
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
            {canShowInFolder() && (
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
            {canShareCaptures() ? (
              <div>
                <Button
                  onClick={() => void shareOut(report)}
                  loading={sharing}
                  leftIcon={<Share2 className="h-4 w-4" aria-hidden />}
                  data-testid="bug-report-share"
                >
                  {tr("share_go")}
                </Button>
                {shareError && (
                  <p role="alert" className="mt-1 text-[var(--color-bad)]">
                    {shareError}
                  </p>
                )}
              </div>
            ) : (
              !isDesktopApp() && (
                <div>
                  <Button onClick={() => browserDownload(report)} leftIcon={<Download className="h-4 w-4" aria-hidden />} data-testid="bug-report-download">
                    {tr("download")}
                  </Button>
                </div>
              )
            )}
            <p>{tr("bug_attach_note")}</p>
            <p>
              <a
                href={ISSUES_URL}
                target="_blank"
                rel="noreferrer"
                onClick={(e) => {
                  e.preventDefault();
                  void openLink(ISSUES_URL);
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

interface Shot {
  name: string;
  base64: string;
  preview: string;
}

function fileToBase64(f: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result).replace(/^data:[^,]*,/, ""));
    r.onerror = () => reject(r.error ?? new Error("read failed"));
    r.readAsDataURL(f);
  });
}

/** Pictures for the report: picked, dropped, or pasted anywhere on the screen. */
function Screenshots({ shots, setShots }: { shots: Shot[]; setShots: (fn: (s: Shot[]) => Shot[]) => void }) {
  const tr = useTr();
  const input = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const count = useRef(shots.length);
  useEffect(() => {
    count.current = shots.length;
  }, [shots.length]);

  const add = async (files: Iterable<File>) => {
    setProblem(null);
    let have = count.current;
    const ok: File[] = [];
    for (const f of files) {
      const why = shotProblem(f, have);
      if (why) {
        setProblem(tr(`bug_shot_${why}`, { name: f.name }));
        continue;
      }
      ok.push(f);
      have++;
    }
    count.current = have;
    const read = await Promise.all(
      ok.map(async (f, i) => {
        const base64 = await fileToBase64(f);
        const name = f.name && f.name !== "image.png" ? f.name : `pasted-${Date.now()}-${i}.png`;
        return { name, base64, preview: `data:${f.type};base64,${base64}` };
      }),
    ).catch(() => [] as Shot[]);
    if (read.length) setShots((s) => [...s, ...read]);
  };
  const addRef = useRef(add);
  useEffect(() => {
    addRef.current = add;
  });
  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if (e.clipboardData?.files.length) void addRef.current(e.clipboardData.files);
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, []);

  return (
    <div className="mt-2 flex flex-col gap-3">
      {shots.length > 0 && (
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(7rem,1fr))] gap-3" data-testid="bug-shots">
          {shots.map((s, i) => (
            <li key={`${i}-${s.name}`} className="relative">
              <img
                src={s.preview}
                alt={s.name}
                className="aspect-video w-full rounded-[var(--radius-field)] border border-[var(--color-border)] object-cover"
              />
              <button
                type="button"
                aria-label={tr("bug_shot_remove", { name: s.name })}
                onClick={() => setShots((all) => all.filter((x) => x !== s))}
                className="absolute end-1.5 top-1.5 rounded-full bg-[var(--color-surface-raised)] p-1 text-[var(--color-text)] shadow"
              >
                <X className="h-3 w-3" aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div
        onDragOver={(e) => {
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setOver(false);
          void add(e.dataTransfer.files);
        }}
        className={
          "flex flex-wrap items-center gap-x-3 gap-y-2 rounded-[var(--radius-field)] border border-dashed px-4 py-3 " +
          (over ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]" : "border-[var(--color-border)]")
        }
      >
        <Button
          size="sm"
          variant="secondary"
          leftIcon={<ImagePlus className="h-4 w-4" aria-hidden />}
          onClick={() => input.current?.click()}
        >
          {tr("bug_shots_add")}
        </Button>
        <span className="text-xs text-[var(--color-muted)]">{tr("bug_shots_hint")}</span>
        <input
          ref={input}
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif"
          multiple
          hidden
          aria-label={tr("bug_shots_add")}
          onChange={(e) => {
            if (e.target.files) void add(e.target.files);
            e.target.value = "";
          }}
        />
      </div>
      {problem && (
        <p role="alert" className="text-xs text-[var(--color-bad)]">
          {problem}
        </p>
      )}
    </div>
  );
}
