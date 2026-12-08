import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { Link, useSearchParams } from "react-router";
import clsx from "clsx";
import { ArrowUp, ChevronRight, Download, File as FileIcon, FileArchive, FilePen, FilePlus, Folder, FolderInput, FolderPlus, Link2, Loader2, MoreHorizontal, PackagePlus, Pencil, RefreshCw, Trash2, X } from "lucide-react";
import {
  EngineError,
  cancelJob,
  checkArchive,
  createArchiveTransfer,
  createTransfer,
  deletePath,
  downloadUrl,
  freeSpace,
  listDir,
  listJobs,
  makeDir,
  renamePath,
  type ArchiveCheck,
  type FreeSpace,
  type FsEntry,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { Dialog } from "../components/Dialog";
import {
  ChmodDialog,
  CopyMoveDialog,
  FileActionsDialog,
  FileJobCard,
  TextFileDialog,
  UnzipDialog,
  type FileJob,
} from "../components/FileOps";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { ProgressBar } from "../components/ProgressBar";
import { logAction } from "../lib/appLog";
import { DEFAULT_EXCLUDES, isArchivePath, needsPassword, parseExcludes, roomFor } from "../lib/archive";
import {
  downloadToPath,
  isDesktopApp,
  pickArchive,
  pickFiles,
  pickFolder,
  pickSavePath,
  showInFolder,
} from "../lib/desktop";
import { errorText, failedWith, needsConnection, withDetails } from "../lib/errorText";
import { formatBytes, percent } from "../lib/format";
import { isPhoneApp, releaseAfterTransfer, releaseCopy } from "../lib/pickedFiles";
import { crumbs, join, localBaseName, normalize, parent, sortEntries, validName } from "../lib/ps4Path";
import { isPackagePath } from "../lib/install";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { errorWords, followTransfers, setStopper, useActivity } from "../state/activity";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { useSettings } from "../state/settings";
import { useSelectedConsole } from "../state/selectedConsole";

const PAGE = 200;
const JOB_POLL_MS = 700;
const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

const pathKey = (addr: string) => `ps4upload.files.path.${addr}`;

type Listing =
  | { state: "loading" }
  | { state: "error"; text: string; connection: boolean }
  | { state: "ok"; entries: FsEntry[]; more: boolean; loadingMore: boolean };

type Ask =
  | { kind: "mkdir" }
  | { kind: "text" }
  | { kind: "rename"; entry: FsEntry }
  | { kind: "delete"; entry: FsEntry }
  | { kind: "more"; entry: FsEntry }
  | { kind: "copy" | "move"; entry: FsEntry }
  | { kind: "chmod"; entry: FsEntry }
  | { kind: "unzip"; entry: FsEntry };

interface DeleteJob {
  id: string;
  name: string;
  done: number;
  total: number;
}

interface DownloadState {
  name: string;
  path: string;
  done: number;
  total: number;
  finished: boolean;
  error?: string;
}

type Notice = { tone: "good" | "bad"; text: string; toTransfers?: boolean; toInstall?: boolean };

/** An archive on this computer to extract into a PS4 folder. */
interface ArchiveAsk {
  src: string;
  dest: string;
}

export default function Files() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_files")} description={tr("files_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <Browser key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function Browser({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const desktop = isDesktopApp();
  // A phone's file window picks files only, not folders.
  const phone = isPhoneApp();
  // A folder asked for in the link (Search's "Open in Files"), else the start folder from
  // Settings when one is set, else the folder open last time.
  const [params] = useSearchParams();
  const asked = params.get("path");
  const [path, setPathState] = useState(() =>
    normalize(
      (asked?.startsWith("/") ? asked : "") ||
        useSettings.getState().startFolder ||
        (safeGetItem(pathKey(addr)) ?? "/"),
    ),
  );
  const [listing, setListing] = useState<Listing>({ state: "loading" });
  const [space, setSpace] = useState<FreeSpace | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [delJob, setDelJob] = useState<DeleteJob | null>(null);
  const [download, setDownload] = useState<DownloadState | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [dragOver, setDragOver] = useState(false);
  const [archive, setArchive] = useState<ArchiveAsk | null>(null);
  const [fileJob, setFileJob] = useState<FileJob | null>(null);
  const addInstall = useInstallQueue((s) => s.add);
  const pathRef = useRef(path);
  useEffect(() => {
    pathRef.current = path;
  }, [path]);

  const setPath = (p: string) => {
    const n = normalize(p);
    safeSetItem(pathKey(addr), n);
    setPathState(n);
  };

  const load = useCallback(
    async (p: string) => {
      setListing({ state: "loading" });
      try {
        const res = await listDir(addr, p, 0, PAGE);
        if (pathRef.current !== p) return;
        setListing({ state: "ok", entries: res.entries, more: res.more, loadingMore: false });
      } catch (e) {
        if (pathRef.current !== p) return;
        setListing({ state: "error", text: errorText(tr, e), connection: needsConnection(e) });
      }
      try {
        const fs = await freeSpace(addr, p);
        if (pathRef.current === p) setSpace(fs.total > 0 ? fs : null);
      } catch {
        if (pathRef.current === p) setSpace(null);
      }
    },
    [addr, tr],
  );

  useEffect(() => {
    void load(path);
  }, [load, path]);

  const loadMore = async () => {
    if (listing.state !== "ok") return;
    const p = path;
    const have = listing.entries;
    setListing({ ...listing, loadingMore: true });
    try {
      const res = await listDir(addr, p, have.length, PAGE);
      if (pathRef.current !== p) return;
      setListing({ state: "ok", entries: [...have, ...res.entries], more: res.more, loadingMore: false });
    } catch (e) {
      setListing({ state: "ok", entries: have, more: true, loadingMore: false });
      setNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  // ------------------------------------------------------------ uploads

  const upload = useCallback(
    async (sources: string[]) => {
      if (sources.length === 0) return;
      const dest = pathRef.current;
      let added = 0;
      let firstError: unknown = null;
      const { start, finish } = useActivity.getState();
      for (const src of sources) {
        try {
          const id = await createTransfer(addr, src, dest);
          // A file picked on a phone was copied into the app: the copy goes once this is over.
          releaseAfterTransfer(id, src);
          followTransfers(start("upload", localBaseName(src), { addr, detail: dest, transfers: [id] }), [id]);
          added++;
        } catch (e) {
          releaseCopy(src);
          finish(start("upload", localBaseName(src), { addr, detail: dest }), "failed", { error: errorWords(e) });
          firstError ??= e;
        }
      }
      logAction(`upload: ${added}/${sources.length} item(s) to ${dest}`);
      if (firstError) {
        setNotice({
          tone: "bad",
          text: `${tr("upload_add_failed", { count: sources.length - added })} ${errorText(tr, firstError)}`,
          toTransfers: added > 0,
        });
      } else {
        setNotice({ tone: "good", text: tr("upload_added", { count: added }), toTransfers: true });
      }
    },
    [addr, tr],
  );

  // Files dropped on the window (desktop app): their paths become uploads into this folder.
  useEffect(() => {
    if (!desktop) return;
    let unlisten: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          const p = event.payload;
          if (p.type === "enter" || p.type === "over") setDragOver(true);
          else if (p.type === "leave") setDragOver(false);
          else if (p.type === "drop") {
            setDragOver(false);
            void upload(p.paths);
          }
        }),
      )
      .then((fn) => {
        if (gone) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // No drag and drop then; the buttons still work.
      });
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [desktop, upload]);

  const pick = async (folder: boolean) => {
    try {
      const picked = folder
        ? await pickFolder(tr("upload_pick_folder"))
        : await pickFiles(tr("upload_pick_files"));
      await upload(picked);
    } catch (e) {
      setNotice({ tone: "bad", text: withDetails(tr, "dialog_failed", e) });
    }
  };

  // ------------------------------------------------------------ archive (extracted on the way)

  const askArchive = (src: string) => {
    if (!isArchivePath(src)) {
      // A phone's file of another kind comes back as its bare name, not copied.
      releaseCopy(src);
      setNotice({ tone: "bad", text: tr("archive_not_archive") });
      return;
    }
    setArchive({ src, dest: pathRef.current });
  };

  const chooseArchive = async () => {
    let picked: string | null;
    try {
      picked = await pickArchive(tr("upload_pick_archive"), tr("archive_filter_name"));
    } catch (e) {
      setNotice({ tone: "bad", text: withDetails(tr, "dialog_failed", e) });
      return;
    }
    if (picked) askArchive(picked);
  };

  const closeArchive = () => {
    if (archive) releaseCopy(archive.src);
    setArchive(null);
  };

  /** Starts the extracting upload; throws for the dialog to say why it did not start. The
   *  password goes to the engine only: never into the log or the history. */
  const startArchive = async ({ src, dest }: ArchiveAsk, password: string, excludes: string[]) => {
    const id = await createArchiveTransfer(addr, src, dest, password || undefined, undefined, excludes);
    releaseAfterTransfer(id, src);
    const { start } = useActivity.getState();
    followTransfers(start("extract", localBaseName(src), { addr, detail: dest, transfers: [id] }), [id]);
    logAction(`archive upload: ${src} extracted into ${dest}`);
    setArchive(null);
    setNotice({ tone: "good", text: tr("archive_added", { name: localBaseName(src) }), toTransfers: true });
  };

  // ------------------------------------------------------------ delete job

  useEffect(() => {
    if (!delJob) return;
    let stopped = false;
    const id = delJob.id;
    const tick = async () => {
      try {
        const jobs = await listJobs(addr);
        if (stopped) return;
        const job = jobs.find((j) => j.id === id);
        const over = !job || ["done", "failed", "cancelled"].includes(job.state);
        if (!over) {
          setDelJob((d) => (d && d.id === id ? { ...d, done: job.done, total: job.total } : d));
          timer = setTimeout(tick, JOB_POLL_MS);
          return;
        }
        setDelJob(null);
        if (job?.state === "failed") {
          setNotice({ tone: "bad", text: failedWith(tr, "delete_failed", job.error) });
        } else if (job?.state === "cancelled") {
          setNotice({ tone: "bad", text: tr("delete_cancelled") });
        } else {
          setNotice({ tone: "good", text: tr("deleted_name", { name: delJob.name }) });
        }
        void load(pathRef.current);
      } catch (e) {
        if (stopped) return;
        setDelJob(null);
        setNotice({ tone: "bad", text: errorText(tr, e) });
        void load(pathRef.current);
      }
    };
    let timer = setTimeout(tick, 200);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
    // Only a new job restarts the loop; progress updates don't.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [delJob?.id, addr]);

  // ------------------------------------------------------------ download (desktop)

  const saveFile = async (entry: FsEntry) => {
    const src = join(path, entry.name);
    let dest: string | null;
    try {
      dest = await pickSavePath(entry.name, tr("download_save_as"));
    } catch (e) {
      setNotice({ tone: "bad", text: withDetails(tr, "dialog_failed", e) });
      return;
    }
    if (!dest) return;
    logAction(`download: ${src}`);
    setDownload({ name: entry.name, path: dest, done: 0, total: entry.size, finished: false });
    const { start, update, finish } = useActivity.getState();
    const act = start("download", entry.name, { addr, detail: dest, totalBytes: entry.size });
    const abort = new AbortController();
    setStopper(act, () => abort.abort());
    let shown = 0;
    try {
      const bytes = await downloadToPath(
        downloadUrl(addr, src),
        dest,
        (done, total) => {
          setDownload((d) => (d ? { ...d, done, total: total || d.total } : d));
          // The history's progress, about once a second.
          const now = Date.now();
          if (now - shown >= 1000) {
            shown = now;
            update(act, { bytes: done, totalBytes: total || entry.size });
          }
        },
        abort.signal,
      );
      finish(act, "done", { bytes, totalBytes: bytes });
      setDownload((d) => (d ? { ...d, finished: true } : d));
    } catch (e) {
      finish(act, abort.signal.aborted ? "stopped" : "failed", abort.signal.aborted ? {} : { error: errorWords(e) });
      setDownload((d) =>
        d ? { ...d, finished: true, error: errorText(tr, e) } : d,
      );
    }
  };

  // ------------------------------------------------------------ rendering

  const entries = listing.state === "ok" ? sortEntries(listing.entries) : [];
  const dateFmt = (mtime: number) => {
    if (!mtime) return "";
    try {
      return new Date(mtime * 1000).toLocaleString(lang, { dateStyle: "medium", timeStyle: "short" });
    } catch {
      return new Date(mtime * 1000).toLocaleString();
    }
  };

  return (
    <div className="relative flex flex-col gap-4">
      {dragOver && (
        <div className="pointer-events-none fixed inset-0 z-30 flex items-center justify-center bg-black/40">
          <div className="surface-panel px-6 py-4 text-base font-semibold">
            {tr("drop_to_upload", { path })}
          </div>
        </div>
      )}

      <Card>
        <div className="flex flex-col gap-3">
          <nav aria-label={tr("files_location")} className="flex min-w-0 flex-wrap items-center gap-1 text-sm" dir="ltr">
            {crumbs(path).map((c, i, all) => (
              <span key={c.path} className="flex items-center gap-1">
                {i > 1 && (
                  <ChevronRight className="h-3.5 w-3.5 text-[var(--color-muted)]" aria-hidden />
                )}
                <button
                  type="button"
                  onClick={() => setPath(c.path)}
                  aria-current={i === all.length - 1 ? "location" : undefined}
                  className={clsx(
                    "rounded px-1.5 py-0.5 font-mono hover:bg-[var(--color-surface-2)]",
                    i === all.length - 1 && "font-semibold",
                  )}
                >
                  {c.name}
                </button>
              </span>
            ))}
          </nav>
          {space && (
            <p className="text-xs text-[var(--color-muted)]">
              {tr("free_space", { free: formatBytes(space.free), total: formatBytes(space.total) })}
            </p>
          )}
          <div className="flex flex-wrap gap-2">
            <Button onClick={() => setPath(parent(path))} disabled={path === "/"} title={tr("up_one_level")}>
              <ArrowUp className="h-4 w-4" aria-hidden />
              <span className="max-sm:sr-only">{tr("up_one_level")}</span>
            </Button>
            <Button onClick={() => void load(path)} title={tr("refresh")}>
              <RefreshCw className="h-4 w-4" aria-hidden />
              <span className="max-sm:sr-only">{tr("refresh")}</span>
            </Button>
            <Button onClick={() => setAsk({ kind: "mkdir" })}>
              <FolderPlus className="h-4 w-4" aria-hidden />
              {tr("new_folder")}
            </Button>
            <Button onClick={() => setAsk({ kind: "text" })}>
              <FilePen className="h-4 w-4" aria-hidden />
              {tr("fileops_new_text")}
            </Button>
            {desktop && (
              <>
                <Button variant="primary" onClick={() => void pick(false)}>
                  <FilePlus className="h-4 w-4" aria-hidden />
                  {tr("upload_files_here")}
                </Button>
                {!phone && (
                  <Button variant="primary" onClick={() => void pick(true)}>
                    <FolderInput className="h-4 w-4" aria-hidden />
                    {tr("upload_folder_here")}
                  </Button>
                )}
                <Button variant="primary" onClick={() => void chooseArchive()}>
                  <FileArchive className="h-4 w-4" aria-hidden />
                  {tr("upload_archive_here")}
                </Button>
              </>
            )}
          </div>
          {desktop ? (
            <p className="text-xs text-[var(--color-muted)]">{tr(phone ? "picked_copy_hint" : "upload_drop_hint")}</p>
          ) : (
            <UploadByPath onUpload={(p) => void upload([p])} onArchive={askArchive} />
          )}
        </div>
      </Card>

      {notice && (
        <div
          role="status"
          className={clsx(
            "flex items-start justify-between gap-3 rounded-[var(--radius-field)] px-4 py-3 text-sm",
            notice.tone === "good"
              ? "bg-[var(--color-good-soft)] text-[var(--color-good)]"
              : "bg-[var(--color-bad-soft)] text-[var(--color-bad)]",
          )}
        >
          <span>
            {notice.text}{" "}
            {notice.toTransfers && (
              <Link to="/transfers" className="font-medium underline underline-offset-2">
                {tr("open_transfers")}
              </Link>
            )}
            {notice.toInstall && (
              <Link to="/install" className="font-medium underline underline-offset-2">
                {tr("open_install")}
              </Link>
            )}
          </span>
          <button type="button" onClick={() => setNotice(null)} aria-label={tr("dismiss")} title={tr("dismiss")}>
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
      )}

      {delJob && (
        <Card>
          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between gap-2 text-sm">
              <span className="min-w-0 truncate">
                {tr("deleting_name", { name: delJob.name })}
                {delJob.total > 0 && ` · ${tr("items_progress", { done: delJob.done, total: delJob.total })}`}
              </span>
              <Button variant="ghost" onClick={() => void cancelJob(addr, delJob.id).catch(() => undefined)}>
                {tr("cancel")}
              </Button>
            </div>
            <ProgressBar
              label={tr("deleting_name", { name: delJob.name })}
              value={delJob.total > 0 ? percent(delJob.done, delJob.total) : null}
              tone="bad"
            />
          </div>
        </Card>
      )}

      {fileJob && (
        <FileJobCard
          key={fileJob.id}
          addr={addr}
          job={fileJob}
          onEnd={(outcome, error) => {
            setFileJob(null);
            const name = fileJob.name;
            const op = fileJob.op;
            const keys = {
              copy: ["fileops_copied_name", "fileops_copy_failed"],
              move: ["fileops_moved_name", "fileops_move_failed"],
              extract: ["unzip_done_name", "unzip_failed"],
            }[op];
            if (outcome === "done") setNotice({ tone: "good", text: tr(keys[0], { name }) });
            else if (outcome === "stopped") setNotice({ tone: "bad", text: tr("fileops_stopped_name", { name }) });
            else setNotice({ tone: "bad", text: failedWith(tr, keys[1], error) });
            void load(pathRef.current);
          }}
        />
      )}

      {download && (
        <Card>
          <div className="flex flex-col gap-2 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="min-w-0 truncate">
                {download.error
                  ? tr("download_failed_name", { name: download.name })
                  : download.finished
                    ? tr("downloaded_name", { name: download.name })
                    : tr("downloading_name", { name: download.name })}
                {!download.error && ` · ${formatBytes(download.done)}`}
                {!download.error && download.total > 0 && ` / ${formatBytes(download.total)}`}
              </span>
              <span className="flex gap-2">
                {download.finished && !download.error && (
                  <Button variant="ghost" onClick={() => void showInFolder(download.path).catch(() => undefined)}>
                    {tr("show_in_folder")}
                  </Button>
                )}
                {download.finished && (
                  <Button variant="ghost" onClick={() => setDownload(null)} aria-label={tr("dismiss")} title={tr("dismiss")}>
                    <X className="h-4 w-4" aria-hidden />
                  </Button>
                )}
              </span>
            </div>
            {download.error ? (
              <p className="error-text text-[var(--color-bad)]">{download.error}</p>
            ) : (
              <ProgressBar
                label={tr("downloading_name", { name: download.name })}
                value={download.finished ? 100 : download.total > 0 ? percent(download.done, download.total) : null}
                tone={download.finished ? "good" : "accent"}
              />
            )}
          </div>
        </Card>
      )}

      <section className="surface-panel overflow-hidden" aria-label={tr("files_list")}>
        {listing.state === "loading" && (
          <p className="flex items-center gap-2 p-4 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
        {listing.state === "error" && (
          <div className="flex flex-col gap-2 p-4 text-sm">
            <p className="text-[var(--color-bad)]">{listing.text}</p>
            {listing.connection && (
              <Link to="/connection" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                {tr("open_connection")}
              </Link>
            )}
          </div>
        )}
        {listing.state === "ok" && entries.length === 0 && (
          <p className="p-4 text-sm text-[var(--color-muted)]">{tr("folder_empty")}</p>
        )}
        {listing.state === "ok" && entries.length > 0 && (
          <ul className="divide-y divide-[var(--color-border)]">
            {entries.map((e) => {
              const full = join(path, e.name);
              const Icon = e.kind === "dir" ? Folder : e.kind === "link" ? Link2 : FileIcon;
              const opens = e.kind !== "file";
              return (
                <li key={e.name} className="flex items-center gap-3 px-3 py-2 sm:px-4">
                  <Icon
                    className={clsx(
                      "h-5 w-5 shrink-0",
                      e.kind === "dir" ? "text-[var(--color-accent-bright)]" : "text-[var(--color-muted)]",
                    )}
                    aria-hidden
                  />
                  <div className="min-w-0 flex-1">
                    {opens ? (
                      <button
                        type="button"
                        onClick={() => setPath(full)}
                        className="block max-w-full truncate text-start text-sm font-medium hover:underline"
                        dir="auto"
                      >
                        {e.name}
                      </button>
                    ) : (
                      <span className="block truncate text-sm" dir="auto">
                        {e.name}
                      </span>
                    )}
                    <span className="block text-xs text-[var(--color-muted)]">
                      {e.kind === "file" ? formatBytes(e.size) : e.kind === "dir" ? tr("kind_folder") : tr("kind_link")}
                      {e.mtime > 0 && <span className="max-sm:hidden"> · {dateFmt(e.mtime)}</span>}
                    </span>
                  </div>
                  <div className="flex shrink-0 items-center">
                    {e.kind === "file" && /\.zip$/i.test(e.name) && (
                      <Button
                        variant="ghost"
                        className="px-2"
                        onClick={() => setAsk({ kind: "unzip", entry: e })}
                        disabled={!!fileJob}
                        aria-label={tr("unzip_name", { name: e.name })}
                        title={tr("unzip")}
                      >
                        <FileArchive className="h-4 w-4" aria-hidden />
                      </Button>
                    )}
                    {e.kind === "file" && isPackagePath(e.name) && (
                      <Button
                        variant="ghost"
                        className="px-2"
                        onClick={() => {
                          addInstall(addr, "console", [full]);
                          setNotice({ tone: "good", text: tr("install_added_name", { name: e.name }), toInstall: true });
                        }}
                        aria-label={tr("install_name", { name: e.name })}
                        title={tr("install_this")}
                      >
                        <PackagePlus className="h-4 w-4" aria-hidden />
                      </Button>
                    )}
                    {e.kind !== "dir" &&
                      (desktop ? (
                        <Button
                          variant="ghost"
                          className="px-2"
                          onClick={() => void saveFile(e)}
                          disabled={!!download && !download.finished}
                          aria-label={tr("download_name", { name: e.name })}
                          title={tr("download")}
                        >
                          <Download className="h-4 w-4" aria-hidden />
                        </Button>
                      ) : (
                        <a
                          href={downloadUrl(addr, full)}
                          download={e.name}
                          className="inline-flex min-h-9 items-center rounded-[var(--radius-control)] px-2 hover:bg-[var(--color-surface-2)]"
                          aria-label={tr("download_name", { name: e.name })}
                          title={tr("download")}
                        >
                          <Download className="h-4 w-4" aria-hidden />
                        </a>
                      ))}
                    <Button
                      variant="ghost"
                      className="px-2"
                      onClick={() => setAsk({ kind: "rename", entry: e })}
                      aria-label={tr("rename_name", { name: e.name })}
                      title={tr("rename")}
                    >
                      <Pencil className="h-4 w-4" aria-hidden />
                    </Button>
                    <Button
                      variant="ghost"
                      className="px-2"
                      onClick={() => setAsk({ kind: "more", entry: e })}
                      aria-label={tr("fileops_more_name", { name: e.name })}
                      title={tr("fileops_more")}
                    >
                      <MoreHorizontal className="h-4 w-4" aria-hidden />
                    </Button>
                    <Button
                      variant="danger"
                      className="px-2"
                      onClick={() => setAsk({ kind: "delete", entry: e })}
                      disabled={!!delJob}
                      aria-label={tr("delete_name", { name: e.name })}
                      title={tr("delete")}
                    >
                      <Trash2 className="h-4 w-4" aria-hidden />
                    </Button>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
        {listing.state === "ok" && listing.more && (
          <div className="border-t border-[var(--color-border)] p-3 text-center">
            <Button onClick={() => void loadMore()} disabled={listing.loadingMore}>
              {listing.loadingMore && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
              {tr("show_more")}
            </Button>
          </div>
        )}
      </section>

      {ask?.kind === "mkdir" && (
        <NameDialog
          title={tr("new_folder")}
          initial=""
          submitLabel={tr("create")}
          onClose={() => setAsk(null)}
          onSubmit={async (name) => {
            const target = join(path, name);
            await makeDir(addr, target);
            logAction(`mkdir: ${target}`);
            setAsk(null);
            void load(path);
          }}
        />
      )}
      {ask?.kind === "rename" && (
        <NameDialog
          title={tr("rename_name", { name: ask.entry.name })}
          initial={ask.entry.name}
          submitLabel={tr("rename")}
          onClose={() => setAsk(null)}
          onSubmit={async (name) => {
            if (name === ask.entry.name) {
              setAsk(null);
              return;
            }
            const from = join(path, ask.entry.name);
            const to = join(path, name);
            await renamePath(addr, from, to);
            logAction(`rename: ${from} -> ${to}`);
            setAsk(null);
            void load(path);
          }}
        />
      )}
      {ask?.kind === "delete" && (
        <ConfirmDelete
          entry={ask.entry}
          onClose={() => setAsk(null)}
          onConfirm={async () => {
            const target = join(path, ask.entry.name);
            const id = await deletePath(addr, target);
            logAction(`delete: ${target} (job ${id})`);
            setAsk(null);
            setDelJob({ id, name: ask.entry.name, done: 0, total: 0 });
          }}
        />
      )}
      {ask?.kind === "text" && (
        <TextFileDialog
          addr={addr}
          dir={path}
          onClose={() => setAsk(null)}
          onDone={(name) => {
            setAsk(null);
            setNotice({ tone: "good", text: tr("fileops_written_name", { name }) });
            void load(path);
          }}
        />
      )}
      {ask?.kind === "more" && (
        <FileActionsDialog
          entry={ask.entry}
          onClose={() => setAsk(null)}
          onPick={(a) => setAsk({ kind: a, entry: ask.entry })}
        />
      )}
      {(ask?.kind === "copy" || ask?.kind === "move") && (
        <CopyMoveDialog
          addr={addr}
          dir={path}
          entry={ask.entry}
          op={ask.kind}
          onClose={() => setAsk(null)}
          onStarted={(job) => {
            setAsk(null);
            setFileJob(job);
          }}
          onMoved={() => {
            setNotice({ tone: "good", text: tr("fileops_moved_name", { name: ask.entry.name }) });
            setAsk(null);
            void load(path);
          }}
        />
      )}
      {ask?.kind === "unzip" && (
        <UnzipDialog
          addr={addr}
          dir={path}
          entry={ask.entry}
          onClose={() => setAsk(null)}
          onStarted={(job) => {
            setAsk(null);
            setFileJob(job);
          }}
        />
      )}
      {ask?.kind === "chmod" && (
        <ChmodDialog
          addr={addr}
          dir={path}
          entry={ask.entry}
          onClose={() => setAsk(null)}
          onDone={(mode) => {
            setNotice({ tone: "good", text: tr("fileops_chmod_done", { name: ask.entry.name, mode }) });
            setAsk(null);
          }}
        />
      )}
      {archive && (
        <ArchiveDialog
          addr={addr}
          ask={archive}
          onClose={closeArchive}
          onStart={(password, excludes) => startArchive(archive, password, excludes)}
        />
      )}
    </div>
  );
}

type ArchiveStep =
  | { step: "checking" }
  | { step: "password"; wrong: boolean }
  | { step: "ready"; check: ArchiveCheck }
  | { step: "error"; text: string; reason?: string };

/** The "Leave out" box starts with the usual clutter, one pattern per line. */
const DEFAULT_EXCLUDES_TEXT = DEFAULT_EXCLUDES.join("\n");

/** Extract an archive into the PS4 folder: read it first (and a .rar's password when it has
 *  one), say what will happen and whether it fits, then start. The files to leave out can be
 *  changed; "Check again" reads the archive with the new list, and Start sends that list. */
function ArchiveDialog({
  addr,
  ask,
  onClose,
  onStart,
}: {
  addr: string;
  ask: ArchiveAsk;
  onClose: () => void;
  onStart: (password: string, excludes: string[]) => Promise<void>;
}) {
  const tr = useTr();
  const [state, setState] = useState<ArchiveStep>({ step: "checking" });
  const [password, setPassword] = useState("");
  const [excludesText, setExcludesText] = useState(DEFAULT_EXCLUDES_TEXT);
  /** The list the shown answer was read with: Start waits for a check of the list as typed. */
  const [checkedExcludes, setCheckedExcludes] = useState<string[]>(() => parseExcludes(DEFAULT_EXCLUDES_TEXT));
  const [busy, setBusy] = useState(false);
  const [startError, setStartError] = useState<string | null>(null);
  const name = localBaseName(ask.src);
  const excludes = parseExcludes(excludesText);
  const excludesChanged = excludes.join("\n") !== checkedExcludes.join("\n");

  const check = useCallback(
    async (pw: string, list: string[]) => {
      setState({ step: "checking" });
      setStartError(null);
      setCheckedExcludes(list);
      try {
        setState({
          step: "ready",
          check: await checkArchive(addr, ask.src, ask.dest, pw || undefined, undefined, list),
        });
      } catch (e) {
        const reason = e instanceof EngineError ? e.reason : undefined;
        if (needsPassword(reason)) setState({ step: "password", wrong: pw !== "" });
        else setState({ step: "error", text: errorText(tr, e), reason });
      }
    },
    [addr, ask.src, ask.dest, tr],
  );

  useEffect(() => {
    void check("", parseExcludes(DEFAULT_EXCLUDES_TEXT));
    // Read once when the dialog opens; the password step and "Check again" ask again themselves.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const start = async () => {
    setBusy(true);
    setStartError(null);
    try {
      await onStart(password, checkedExcludes);
    } catch (e) {
      setBusy(false);
      const reason = e instanceof EngineError ? e.reason : undefined;
      if (needsPassword(reason)) setState({ step: "password", wrong: password !== "" });
      else setStartError(errorText(tr, e));
    }
  };

  const room = state.step === "ready" ? roomFor(state.check) : null;
  const leaveOut = (
    <label className="flex flex-col gap-1">
      <span className="text-[var(--color-muted)]">{tr("archive_leave_out")}</span>
      <textarea
        className={clsx(fieldClass, "py-1.5 font-mono text-xs")}
        rows={4}
        value={excludesText}
        onChange={(e) => setExcludesText(e.target.value)}
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
      />
      <span className="text-xs text-[var(--color-muted)]">{tr("archive_leave_out_hint")}</span>
    </label>
  );
  return (
    <Dialog title={tr("archive_title", { name })} onClose={onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={ask.src}>
          {ask.src}
        </p>
        {state.step === "checking" && (
          <p className="flex items-center gap-2 text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("archive_checking")}
          </p>
        )}
        {state.step === "password" && (
          <form
            className="flex flex-col gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              if (password) void check(password, excludes);
            }}
          >
            <p role={state.wrong ? "alert" : undefined} className={state.wrong ? "text-[var(--color-bad)]" : undefined}>
              {tr(state.wrong ? "err_archive_password_wrong" : "err_archive_password_required")}
            </p>
            <label className="flex flex-col gap-1">
              <span className="text-[var(--color-muted)]">{tr("archive_password")}</span>
              <input
                type="password"
                className={fieldClass}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                dir="ltr"
              />
            </label>
            <div className="flex justify-end gap-2">
              <Button onClick={onClose}>{tr("cancel")}</Button>
              <Button type="submit" variant="primary" disabled={!password}>
                {tr("archive_continue")}
              </Button>
            </div>
          </form>
        )}
        {state.step === "error" && (
          <>
            <p role="alert" className="error-text text-[var(--color-bad)]">
              {state.text}
            </p>
            {/* Nothing left to upload: the list may be what to change. */}
            {state.reason === "archive_empty" && leaveOut}
            <div className="flex justify-end gap-2">
              <Button onClick={onClose}>{tr("close")}</Button>
              {state.reason === "archive_empty" && (
                <Button variant="primary" onClick={() => void check(password, excludes)} disabled={!excludesChanged}>
                  {tr("archive_check_again")}
                </Button>
              )}
            </div>
          </>
        )}
        {state.step === "ready" && (
          <>
            <p>
              {tr("archive_summary", { count: state.check.files, size: formatBytes(state.check.bytes) })}
            </p>
            <p>
              {tr("archive_into")}{" "}
              <span className="font-mono" dir="ltr">
                {ask.dest}
              </span>
            </p>
            <p className="text-[var(--color-muted)]">{tr("archive_replaces")}</p>
            {state.check.leftOut > 0 && (
              <p className="text-[var(--color-muted)]">{tr("archive_left_out", { count: state.check.leftOut })}</p>
            )}
            {leaveOut}
            {room === "fits" && (
              <p className="text-[var(--color-muted)]">
                {tr("archive_free", { free: formatBytes(state.check.freeBytes ?? 0) })}
              </p>
            )}
            {room === "unknown" && <p className="text-[var(--color-muted)]">{tr("archive_free_unknown")}</p>}
            {room === "no_room" && (
              <p role="alert" className="text-[var(--color-bad)]">
                {tr("archive_no_room", {
                  size: formatBytes(state.check.bytes),
                  free: formatBytes(state.check.freeBytes ?? 0),
                })}
              </p>
            )}
            {startError && (
              <p role="alert" className="error-text text-[var(--color-bad)]">
                {startError}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button onClick={onClose}>{tr("cancel")}</Button>
              {excludesChanged && (
                <Button onClick={() => void check(password, excludes)} disabled={busy}>
                  {tr("archive_check_again")}
                </Button>
              )}
              <Button
                variant="primary"
                onClick={() => void start()}
                disabled={busy || room === "no_room" || excludesChanged}
              >
                {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
                {tr("archive_start")}
              </Button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}

/** Browser (no native dialog): upload by typing a path on the computer the engine runs on. */
function UploadByPath({
  onUpload,
  onArchive,
}: {
  onUpload: (path: string) => void;
  /** A typed .zip, .7z, .rar or tar can be extracted into the folder instead. */
  onArchive: (path: string) => void;
}) {
  const tr = useTr();
  const [value, setValue] = useState("");
  const archive = isArchivePath(value);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const v = value.trim();
    if (!v) return;
    onUpload(v);
    setValue("");
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-2 sm:flex-row sm:items-end">
      <label className="flex flex-1 flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("upload_by_path")}</span>
        <input
          className={fieldClass}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={tr("upload_by_path_placeholder")}
          autoComplete="off"
          spellCheck={false}
          dir="ltr"
        />
      </label>
      <Button type="submit" variant="primary" disabled={!value.trim()}>
        {tr("upload_here")}
      </Button>
      {archive && (
        <Button
          onClick={() => {
            onArchive(value.trim());
            setValue("");
          }}
        >
          <FileArchive className="h-4 w-4" aria-hidden />
          {tr("archive_extract_here")}
        </Button>
      )}
    </form>
  );
}

function NameDialog({
  title,
  initial,
  submitLabel,
  onClose,
  onSubmit,
}: {
  title: string;
  initial: string;
  submitLabel: string;
  onClose: () => void;
  onSubmit: (name: string) => Promise<void>;
}) {
  const tr = useTr();
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const n = name.trim();
    if (!validName(n)) {
      setError(tr("name_invalid"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSubmit(n);
    } catch (err) {
      setError(errorText(tr, err));
      setBusy(false);
    }
  };
  return (
    <Dialog title={title} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("name")}</span>
          <input
            className={fieldClass}
            value={name}
            onChange={(e) => setName(e.target.value)}
            maxLength={255}
            autoComplete="off"
            spellCheck={false}
            dir="auto"
            aria-invalid={error ? true : undefined}
          />
        </label>
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {submitLabel}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function ConfirmDelete({
  entry,
  onClose,
  onConfirm,
}: {
  entry: FsEntry;
  onClose: () => void;
  onConfirm: () => Promise<void>;
}) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const go = async () => {
    setBusy(true);
    setError(null);
    try {
      await onConfirm();
    } catch (err) {
      setError(errorText(tr, err));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("delete_name", { name: entry.name })} onClose={onClose}>
      <p className="text-sm">
        {entry.kind === "dir" ? tr("delete_folder_confirm") : tr("delete_file_confirm")}
      </p>
      {error && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
      <div className="mt-4 flex justify-end gap-2">
        <Button onClick={onClose}>{tr("cancel")}</Button>
        <Button variant="danger" onClick={() => void go()} disabled={busy}>
          {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
          {tr("delete")}
        </Button>
      </div>
    </Dialog>
  );
}
