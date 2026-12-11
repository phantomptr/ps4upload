import { namesIn } from "../lib/folderNames";
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type MouseEvent } from "react";
import { Link, useSearchParams } from "react-router";
import { takeOpenedArchives, useOpenedArchives } from "../layout/OpenedWithApp";
import { canBrowsePhone } from "../lib/androidStorage";
import clsx from "clsx";
import {
  ArrowDown,
  ArrowUp,
  ChevronRight,
  ClipboardPaste,
  Copy,
  Download,
  File as FileIcon,
  FileArchive,
  FilePen,
  FilePlus,
  Folder,
  FolderInput,
  FolderOpen,
  FolderPlus,
  HardDrive,
  History,
  Info,
  House,
  KeyRound,
  Link2,
  Loader2,
  MonitorUp,
  PackagePlus,
  Pencil,
  Rocket,
  Star,
  RefreshCw,
  Ruler,
  Scissors,
  Search as SearchIcon,
  Trash2,
  X, Columns2 } from "lucide-react";
import {
  EngineError,
  cancelJob,
  checkArchive,
  copyPath,
  createArchiveTransfer,
  createTransfer,
  deletePath,
  downloadUrl,
  freeSpace,
  getVolumes,
  listDir,
  listJobs,
  makeDir,
  movePath,
  renamePath,
  type ArchiveCheck,
  type FreeSpace,
  type FsEntry,
} from "../api/engine";
import { namedDrive } from "../lib/driveNames";
import { driveRows, type DriveRow } from "../lib/drives";
import { loadRecent, saveRecent, withRecent } from "../lib/recentPaths";
import { readSavedFolders, SAVED_FOLDERS_MAX, toggleSavedFolder } from "../lib/savedFolders";
import { SHARED_EVENT } from "../state/sharedPrefs";
import { BrowseEngine } from "../components/BrowseEngine";
import { Button, EmptyState, ErrorCard, OverflowMenu, RateFigures, useConfirm, type OverflowMenuItem } from "../components";
import { BrowserPick } from "../components/BrowserPick";
import { FolderDiffNote } from "../components/FolderDiffNote";
import { LocalPane } from "../components/LocalPane";
import { Card, PageHeader } from "../components/Card";
import { Dialog } from "../components/Dialog";
import {
  ChmodDialog,
  CopyMoveDialog,
  PropertiesDialog,
  FileJobCard,
  TextFileDialog,
  UnzipDialog,
  type FileJob,
} from "../components/FileOps";
import { CopyToPs4Dialog } from "../components/CopyToPs4";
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
  canShowInFolder,
  showInFolder,
} from "../lib/desktop";
import { useEdgeFade } from "../lib/edgeFade";
import { errorText, failedWith, needsConnection, withDetails } from "../lib/errorText";
import { formatBytes, percent } from "../lib/format";
import { isPhoneApp, releaseAfterTransfer, releaseCopy } from "../lib/pickedFiles";
import { crumbs, join, localBaseName, normalize, parent, validName } from "../lib/ps4Path";
import { isPackagePath } from "../lib/install";
import { usePayloadsStore } from "../lib/payloads";
import { isHelperName, isPayloadName, runPayload, RunRefused } from "../lib/runPayload";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { errorWords, followTransfers, setStopper, track, useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { useSettings } from "../state/settings";
import { useSelectedConsole } from "../state/selectedConsole";
import { pushNotice } from "../state/toasts";
import {
  filesKeyAction,
  nextSort,
  parseSort,
  pressesControl,
  pruneSelection,
  sortFiles,
  toggleSelection,
  typingIn,
  type FilesClip,
  type SortKey,
  type SortOrder,
} from "./files/filesView";
import { SelectionBar, type SelectionAction } from "./files/SelectionBar";
import { useFolderSizes } from "../lib/useFolderSizes";
import { formatDate } from "../lib/formatDate";

const PAGE = 200;
const JOB_POLL_MS = 700;
const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

const pathKey = (addr: string) => `ps4upload.files.path.${addr}`;
const SORT_KEY = "ps4upload.files.sort";
const MAC = typeof navigator !== "undefined" && /Macintosh|Mac OS X/.test(navigator.userAgent);

type Listing =
  | { state: "loading" }
  | { state: "error"; error: unknown; connection: boolean }
  | { state: "ok"; entries: FsEntry[]; more: boolean; loadingMore: boolean };

type Ask =
  | { kind: "mkdir" }
  | { kind: "text" }
  | { kind: "rename"; entry: FsEntry }
  | { kind: "copy" | "move"; entry: FsEntry }
  | { kind: "copy_to"; entries: FsEntry[] }
  | { kind: "chmod"; entry: FsEntry }
  | { kind: "unzip"; entry: FsEntry }
  | { kind: "props"; entry: FsEntry };

interface DeleteJob {
  id: string;
  name: string;
  done: number;
  total: number;
}

/** What a download is saved as: a folder comes as a zip. */
const downloadName = (e: FsEntry) => (e.kind === "dir" ? `${e.name}.zip` : e.name);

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

const TWO_PANE_KEY = "ps4upload.files.twoPane.v1";

export default function Files() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_files")} description={tr("files_intro")} className="max-md:sr-only" />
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
  // A phone's file window picks files only, not folders, and copies them into the app; the
  // Android app's own (components/PhoneFiles) does neither.
  const phone = isPhoneApp();
  const inPlace = !phone || canBrowsePhone();
  // A folder asked for in the link (Search's "Open in Files"), else the start folder from
  // Settings when one is set, else the folder open last time.
  const [params, setParams] = useSearchParams();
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
  const [drives, setDrives] = useState<DriveRow[]>([]);
  useEffect(() => {
    let gone = false;
    getVolumes(addr, { quiet: true }).then(
      (v) => !gone && setDrives(driveRows(v)),
      () => !gone && setDrives([]),
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  const [ask, setAsk] = useState<Ask | null>(null);
  // "Copy to another PS4" shows once another PS4 is saved.
  const consoles = useConsolesStore((s) => s.consoles);
  const otherPs4s = useMemo(() => consoles.filter((c) => c.addr !== addr), [consoles, addr]);
  const [delJob, setDelJob] = useState<DeleteJob | null>(null);
  const [download, setDownload] = useState<DownloadState | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [dragOver, setDragOver] = useState(false);
  const [archive, setArchive] = useState<ArchiveAsk | null>(null);
  const [fileJob, setFileJob] = useState<FileJob | null>(null);
  const addInstall = useInstallQueue((s) => s.add);
  const { confirm, dialog: confirmDialog } = useConfirm();
  const listedRef = useRef<{ path: string; names: ReadonlyMap<string, FsEntry["kind"]>; whole: boolean }>({ path: "", names: new Map(), whole: false });
  // "This computer" beside the PS4 (the engine's computer), as on the sibling app; kept.
  const [twoPane, setTwoPaneState] = useState(() => safeGetItem(TWO_PANE_KEY) === "1");
  const setTwoPane = (on: boolean) => {
    setTwoPaneState(on);
    safeSetItem(TWO_PANE_KEY, on ? "1" : "0");
  };
  const [sort, setSortState] = useState<SortOrder>(() => parseSort(safeGetItem(SORT_KEY)));
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [anchor, setAnchor] = useState<string | null>(null);
  const [clip, setClip] = useState<FilesClip | null>(null);
  /** Several deletes run one after another: the folder and the names still to go. */
  const delBatch = useRef<{ dir: string; current: string; rest: string[]; count: number } | null>(null);
  /** A paste runs one copy or move after another: what is left of it. */
  const pasteBatch = useRef<{ clip: FilesClip; dest: string; current: string; rest: string[] } | null>(null);
  /** A batch ended because the person left: what that said stays until something new starts. */
  const leftNote = useRef(false);
  // Leaving Files, or going to another PS4, ends what is left of a batch: it must never go on by
  // itself when the person comes back (the same names may be new files by then). The one item
  // under way finishes on the PS4.
  const endBatches = () => {
    const said: string[] = [];
    const del = delBatch.current;
    if (del && del.rest.length > 0) {
      delBatch.current = null;
      said.push(tr("files_delete_left", { name: del.current, done: del.count - del.rest.length, count: del.count }));
    }
    const put = pasteBatch.current;
    if (put && put.rest.length > 0) {
      pasteBatch.current = null;
      const count = put.clip.names.length;
      said.push(tr("files_paste_left", { name: put.current, done: count - put.rest.length, count }));
      // Paste goes on with these, when the person asks for it.
      setClip({ ...put.clip, names: put.rest });
      // Ends a loop still waiting for its current item.
      put.rest = [];
    }
    if (said.length === 0) return;
    leftNote.current = true;
    const text = said.join(" ");
    setNotice({ tone: "bad", text });
    pushNotice("warn", text);
  };
  const endBatchesRef = useRef(endBatches);
  useEffect(() => {
    endBatchesRef.current = endBatches;
  });
  useEffect(() => () => endBatchesRef.current(), []);
  const pathRef = useRef(path);
  useEffect(() => {
    pathRef.current = path;
  }, [path]);

  const [recent, setRecent] = useState<string[]>(() => loadRecent(addr));
  // The folders saved to upload to again (lib/savedFolders).
  const [savedFolders, setSavedFolders] = useState<string[]>(readSavedFolders);
  useEffect(() => {
    const read = () => setSavedFolders(readSavedFolders());
    read();
    window.addEventListener(SHARED_EVENT, read);
    return () => window.removeEventListener(SHARED_EVENT, read);
  }, []);
  const folderSaved = savedFolders.includes(path);
  const setPath = (p: string) => {
    const n = normalize(p);
    safeSetItem(pathKey(addr), n);
    setRecent((list) => {
      const next = withRecent(list, n);
      saveRecent(addr, next);
      return next;
    });
    setPathState(n);
    setSelected(new Set());
    setAnchor(null);
  };

  // A link followed while this screen is kept opens its folder too. The address is used up, so
  // coming back shows the folder it was left in.
  useEffect(() => {
    if (asked === null) return;
    if (asked.startsWith("/") && normalize(asked) !== pathRef.current) setPath(asked);
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("path");
        return q;
      },
      { replace: true },
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [asked]);

  // Each read of a folder has a number, and only the newest one is shown: two reads of one folder
  // (Refresh while the first is on its way, a reload after a delete, a switch to another PS4 in
  // the same folder) can answer out of order, and the older answer must not replace the newer.
  const loadSeq = useRef(0);
  const load = useCallback(
    async (p: string) => {
      const seq = ++loadSeq.current;
      const current = () => loadSeq.current === seq && pathRef.current === p;
      setListing({ state: "loading" });
      try {
        const res = await listDir(addr, p, 0, PAGE);
        if (!current()) return;
        setListing({ state: "ok", entries: res.entries, more: res.more, loadingMore: false });
      } catch (e) {
        if (!current()) return;
        setListing({ state: "error", error: e, connection: needsConnection(e) });
      }
      try {
        const fs = await freeSpace(addr, p);
        if (current()) setSpace(fs.total > 0 ? fs : null);
      } catch {
        if (current()) setSpace(null);
      }
    },
    [addr],
  );

  useEffect(() => {
    void load(path);
  }, [load, path]);

  const loadMore = async () => {
    if (listing.state !== "ok") return;
    const p = path;
    const have = listing.entries;
    // A next page belongs to the read it continues: after a refresh it would be added twice.
    const seq = loadSeq.current;
    const current = () => loadSeq.current === seq && pathRef.current === p;
    setListing({ ...listing, loadingMore: true });
    try {
      const res = await listDir(addr, p, have.length, PAGE);
      if (!current()) return;
      setListing({ state: "ok", entries: [...have, ...res.entries], more: res.more, loadingMore: false });
    } catch (e) {
      if (!current()) return;
      setListing({ state: "ok", entries: have, more: true, loadingMore: false });
      setNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  // ------------------------------------------------------------ uploads

  const upload = useCallback(
    async (all: string[]) => {
      if (all.length === 0) return;
      const dest = pathRef.current;
      // Names already in this folder: ask before replacing them (or leave them out). The list on
      // screen may be its first page only, or still on its way: the whole folder is read then.
      let here: ReadonlyMap<string, FsEntry["kind"]>;
      if (listedRef.current.path === dest && listedRef.current.whole) here = listedRef.current.names;
      else {
        try {
          here = await namesIn(addr, dest);
        } catch (e) {
          for (const src of all) releaseCopy(src);
          setNotice({ tone: "bad", text: errorText(tr, e) });
          return;
        }
      }
      const clashes = all.filter((src) => here.has(localBaseName(src)));
      const dirs = new Set([...here].filter(([, kind]) => kind === "dir").map(([name]) => name));
      let sources = all;
      if (clashes.length > 0) {
        const replace = await confirm({
          title: tr("upload_replace_title", { count: clashes.length }),
          // A folder over a folder: what it would change, for the first few.
          body: (
            <div className="flex flex-col gap-2">
              <p>{tr("upload_replace_body")}</p>
              {clashes
                .filter((src) => dirs.has(localBaseName(src)))
                .slice(0, 3)
                .map((src) => (
                  <FolderDiffNote key={src} addr={addr} src={src} dest={join(dest, localBaseName(src))} />
                ))}
            </div>
          ),
          details: clashes.map(localBaseName),
          confirmLabel: tr("upload_replace"),
          cancelLabel: tr("upload_skip_these"),
          // Replacing overwrites what is on the PS4: the red button, and Enter lands on Skip.
          danger: true,
        });
        if (!replace) {
          sources = all.filter((src) => !clashes.includes(src));
          for (const src of clashes) releaseCopy(src);
        }
        if (sources.length === 0) return;
      }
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
    [addr, tr, confirm],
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

  // An archive another app shared: its question, as if picked here.
  const shared = useOpenedArchives((s) => s.archives);
  useEffect(() => {
    if (shared.length === 0) return;
    const [first, ...rest] = takeOpenedArchives();
    rest.forEach((p) => releaseCopy(p));
    if (first) setArchive({ src: first, dest: pathRef.current });
  }, [shared]);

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
        const batch = delBatch.current;
        if (job?.state !== "failed" && job?.state !== "cancelled" && batch && batch.rest.length > 0) {
          const next = batch.rest.shift() as string;
          batch.current = next;
          try {
            await startDelete(batch.dir, next);
          } catch (e) {
            delBatch.current = null;
            setDelJob(null);
            setNotice({ tone: "bad", text: errorText(tr, e) });
            void load(pathRef.current);
          }
          return;
        }
        delBatch.current = null;
        setDelJob(null);
        if (job?.state === "failed") {
          setNotice({ tone: "bad", text: failedWith(tr, "delete_failed", job.error) });
        } else if (job?.state === "cancelled") {
          setNotice({ tone: "bad", text: tr("delete_cancelled") });
        } else if (leftNote.current) {
          // What was said on leaving is still on screen.
          leftNote.current = false;
        } else if (batch && batch.count > 1) {
          setNotice({ tone: "good", text: tr("files_deleted_count", { count: batch.count }) });
        } else {
          setNotice({ tone: "good", text: tr("deleted_name", { name: delJob.name }) });
        }
        void load(pathRef.current);
      } catch (e) {
        if (stopped) return;
        delBatch.current = null;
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
    const entrySize = entry.kind === "file" ? entry.size : 0;
    let dest: string | null;
    try {
      dest = await pickSavePath(downloadName(entry), tr("download_save_as"));
    } catch (e) {
      setNotice({ tone: "bad", text: withDetails(tr, "dialog_failed", e) });
      return;
    }
    if (!dest) return;
    logAction(`download: ${src}`);
    setDownload({ name: entry.name, path: dest, done: 0, total: entrySize, finished: false });
    const { start, update, finish } = useActivity.getState();
    const act = start("download", entry.name, { addr, detail: dest, totalBytes: entrySize });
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
            update(act, { bytes: done, totalBytes: total || entrySize });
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

  // ------------------------------------------------------------ delete, paste

  const entries = useMemo(() => (listing.state === "ok" ? sortFiles(listing.entries, sort) : []), [listing, sort]);
  // Folder sizes once measured (lib/useFolderSizes.ts); "Folder" until then.
  const folderSizes = useFolderSizes(addr, path);
  const sizeText = (e: { kind: string; name: string; size: number }) => {
    if (e.kind === "file") return formatBytes(e.size);
    if (e.kind !== "dir") return tr("kind_link");
    const s = folderSizes.of(e.name);
    return s ? `${s.partial ? "≥ " : ""}${formatBytes(s.bytes)}` : tr("kind_folder");
  };
  // What this folder holds, for the upload's "already there" question.
  useEffect(() => {
    listedRef.current =
      listing.state === "ok"
        ? { path, names: new Map(listing.entries.map((e) => [e.name, e.kind])), whole: !listing.more }
        : { path, names: new Map(), whole: false };
  }, [listing, path]);

  const startDelete = async (dir: string, name: string) => {
    const target = join(dir, name);
    const id = await deletePath(addr, target);
    logAction(`delete: ${target} (job ${id})`);
    setDelJob({ id, name, done: 0, total: 0 });
  };

  /** Asks, then deletes the named rows of this folder one after another. */
  const askDelete = async (names: string[]) => {
    if (names.length === 0 || delJob) return;
    const one = names.length === 1 ? entries.find((e) => e.name === names[0]) : undefined;
    const drive = namedDrive(pathRef.current, drives);
    const what = one
      ? tr(one.kind === "dir" ? "delete_folder_confirm" : "delete_file_confirm")
      : tr("files_delete_many_confirm");
    const ok = await confirm({
      title: one ? tr("delete_name", { name: one.name }) : tr("files_delete_count", { count: names.length }),
      body: drive ? `${what}\n${tr("drive_name_on", { drive })}` : what,
      details: one ? undefined : names,
      danger: true,
      confirmLabel: tr("delete"),
    });
    if (!ok) return;
    const dir = pathRef.current;
    leftNote.current = false;
    delBatch.current = { dir, current: names[0], rest: names.slice(1), count: names.length };
    setSelected(new Set());
    try {
      await startDelete(dir, names[0]);
    } catch (e) {
      delBatch.current = null;
      setNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  // One question at a time: a double click lands before the question is on screen.
  const asking = useRef(false);
  /** Asks, then runs a payload that is on the PS4 (never the helper). */
  const askRun = async (entry: FsEntry) => {
    if (asking.current) return;
    if (isHelperName(entry.name)) {
      setNotice({ tone: "bad", text: tr("files_run_helper") });
      return;
    }
    const port = usePayloadsStore.getState().portFor(addr);
    const path = join(pathRef.current, entry.name);
    asking.current = true;
    const yes = await confirm({
      title: tr("files_run_title", { name: entry.name }),
      body: `${tr("files_run_body", { port })}\n${tr("payloads_warn_trust")}`,
      confirmLabel: tr("files_run"),
    });
    if (!yes) {
      asking.current = false;
      return;
    }
    logAction(`payload: run ${path} on port ${port}`);
    try {
      const sent = await track("payload", entry.name, { addr, detail: String(port) }, () =>
        runPayload(addr, path, entry.size, port),
      );
      setNotice({ tone: "good", text: tr("payloads_sent", { size: formatBytes(sent.bytes), port }) });
    } catch (e) {
      const text =
        e instanceof RunRefused
          ? tr(e.problem === "helper" ? "files_run_helper" : "payloads_err_file")
          : e instanceof EngineError && e.status === 502 && e.reason === "unreachable"
            ? withDetails(tr, "payloads_err_loader", e, { port })
            : errorText(tr, e);
      setNotice({ tone: "bad", text });
    } finally {
      asking.current = false;
    }
  };

  const finishPaste = () => {
    const b = pasteBatch.current;
    pasteBatch.current = null;
    if (!b) return;
    if (b.clip.op === "cut") setClip(null);
    const count = b.clip.names.length;
    setNotice({ tone: "good", text: tr(b.clip.op === "cut" ? "files_moved_count" : "files_copied_count", { count }) });
    void load(pathRef.current);
  };

  /** The next copy or move of the paste; one that runs as a job on the PS4 goes on when it ends. */
  const pasteNext = async () => {
    const b = pasteBatch.current;
    if (!b) return;
    const op = b.clip.op === "cut" ? "move" : "copy";
    while (b.rest.length > 0) {
      const name = b.rest.shift() as string;
      b.current = name;
      const from = join(b.clip.dir, name);
      const to =
        op === "copy" && b.clip.dir === b.dest ? join(b.dest, tr("fileops_copy_name", { name })) : join(b.dest, name);
      if (b.dest === from || b.dest.startsWith(`${from}/`)) {
        pasteBatch.current = null;
        setNotice({ tone: "bad", text: `${tr("files_paste_failed_name", { name })} ${tr("fileops_dest_inside")}` });
        void load(pathRef.current);
        return;
      }
      const { start, finish } = useActivity.getState();
      const act = start(op, name, { addr, detail: to });
      try {
        const r = op === "copy" ? await copyPath(addr, from, to, false) : await movePath(addr, from, to, false);
        logAction(`${op}: ${from} -> ${to}${r.job ? ` (job ${r.job})` : ""}`);
        if (r.job) {
          setFileJob({ id: r.job, op, name, act });
          return;
        }
        finish(act, "done");
      } catch (e) {
        finish(act, "failed", { error: errorWords(e) });
        pasteBatch.current = null;
        setNotice({ tone: "bad", text: `${tr("files_paste_failed_name", { name })} ${errorText(tr, e)}` });
        void load(pathRef.current);
        return;
      }
    }
    // Ended meanwhile (the person left): nothing more to say or to take over.
    if (pasteBatch.current === b) finishPaste();
  };

  const canPaste = !!clip && !fileJob && !(clip.op === "cut" && clip.dir === path);
  const paste = () => {
    if (!clip || !canPaste) return;
    leftNote.current = false;
    pasteBatch.current = { clip, dest: pathRef.current, current: clip.names[0], rest: [...clip.names] };
    void pasteNext();
  };

  const toClip = (op: FilesClip["op"], picks: string[]) => {
    if (picks.length === 0) return;
    setClip({ op, dir: path, names: picks });
    setSelected(new Set());
  };

  // ------------------------------------------------------------ rendering

  const names = entries.map((e) => e.name);
  const selectedHere = pruneSelection(selected, names);
  const picked = entries.filter((e) => selectedHere.has(e.name));
  const pickedNames = picked.map((e) => e.name);
  const onlyOne = picked.length === 1 ? picked[0] : null;
  const pickedPkgs = picked.filter((e) => e.kind === "file" && isPackagePath(e.name));
  const allSelected = entries.length > 0 && picked.length === entries.length;

  const openEntry = (e: FsEntry) => {
    if (e.kind !== "file") setPath(join(path, e.name));
  };
  const clickBox = (name: string, ev: MouseEvent) => {
    setSelected(toggleSelection(selectedHere, names, name, { shift: ev.shiftKey, anchor }));
    setAnchor(name);
  };
  const changeSort = (key: SortKey) => {
    const next = nextSort(sort, key);
    safeSetItem(SORT_KEY, `${next.key}:${next.dir}`);
    setSortState(next);
  };
  const browserDownload = (e: FsEntry) => {
    const a = document.createElement("a");
    a.href = downloadUrl(addr, join(path, e.name));
    a.download = downloadName(e);
    a.click();
  };

  // The list's keys, read through a ref so the listener is added once.
  const onKey = (ev: KeyboardEvent) => {
    if (ev.defaultPrevented || typingIn(ev.target)) return;
    if (ask || archive || document.querySelector('[role="dialog"], [role="menu"]')) return;
    const action = filesKeyAction(ev, MAC);
    if (!action) return;
    if (action === "open" && pressesControl(ev.target)) return;
    // Text picked on the page is copied as text.
    if ((action === "copy" || action === "cut") && window.getSelection()?.toString()) return;
    switch (action) {
      case "select-all":
        if (listing.state !== "ok") return;
        setSelected(new Set(names));
        break;
      case "copy":
      case "cut":
        if (picked.length === 0) return;
        toClip(action, pickedNames);
        break;
      case "paste":
        if (!canPaste) return;
        paste();
        break;
      case "delete":
        if (picked.length === 0 || delJob) return;
        void askDelete(pickedNames);
        break;
      case "rename":
        if (!onlyOne) return;
        setAsk({ kind: "rename", entry: onlyOne });
        break;
      case "refresh":
        void load(path);
        break;
      case "up":
        if (path === "/") return;
        setPath(parent(path));
        break;
      case "open":
        if (!onlyOne || onlyOne.kind === "file") return;
        openEntry(onlyOne);
        break;
      case "clear":
        if (picked.length === 0) return;
        setSelected(new Set());
        break;
    }
    ev.preventDefault();
  };
  const keyRef = useRef(onKey);
  useEffect(() => {
    keyRef.current = onKey;
  });
  useEffect(() => {
    const fn = (ev: KeyboardEvent) => keyRef.current(ev);
    window.addEventListener("keydown", fn);
    return () => window.removeEventListener("keydown", fn);
  }, []);

  const selectionActions: SelectionAction[] = [
    ...(onlyOne && onlyOne.kind !== "file"
      ? [{ label: tr("files_open"), icon: FolderOpen, onClick: () => openEntry(onlyOne) }]
      : []),
    // A folder comes as a zip.
    ...(onlyOne
      ? [
          {
            label: tr("download"),
            icon: Download,
            onClick: () => (desktop ? void saveFile(onlyOne) : browserDownload(onlyOne)),
            disabled: desktop && !!download && !download.finished,
          },
        ]
      : []),
    ...(onlyOne ? [{ label: tr("rename"), icon: Pencil, onClick: () => setAsk({ kind: "rename", entry: onlyOne }) }] : []),
    // Every picked package goes on the install list, in the order shown.
    ...(pickedPkgs.length > 0
      ? [
          {
            label: tr("files_install_picked", { count: pickedPkgs.length }),
            icon: PackagePlus,
            onClick: () => {
              addInstall(addr, "console", pickedPkgs.map((e) => join(path, e.name)));
              setNotice({ tone: "good", text: tr("install_added_count", { count: pickedPkgs.length }), toInstall: true });
            },
          },
        ]
      : []),
    { label: tr("fileops_copy"), icon: Copy, onClick: () => toClip("copy", pickedNames) },
    ...(otherPs4s.length > 0 && picked.length > 0
      ? [{ label: tr("copyto_action"), icon: MonitorUp, onClick: () => setAsk({ kind: "copy_to", entries: picked }) }]
      : []),
    { label: tr("files_cut"), icon: Scissors, onClick: () => toClip("cut", pickedNames) },
    { label: tr("delete"), icon: Trash2, onClick: () => void askDelete(pickedNames), disabled: !!delJob, danger: true },
  ];

  const menuIcon = "h-3.5 w-3.5";
  const rowMenu = (e: FsEntry): OverflowMenuItem[] => {
    const full = join(path, e.name);
    const items: OverflowMenuItem[] = [];
    if (e.kind !== "file") items.push({ label: tr("files_open"), icon: <FolderOpen className={menuIcon} />, onSelect: () => openEntry(e) });
    items.push({
      label: tr("download"),
      icon: <Download className={menuIcon} />,
      onSelect: () => (desktop ? void saveFile(e) : browserDownload(e)),
      disabled: desktop && !!download && !download.finished,
    });
    if (e.kind === "file" && isPayloadName(e.name))
      items.push({ label: tr("files_run"), icon: <Rocket className={menuIcon} />, onSelect: () => void askRun(e) });
    if (e.kind === "file" && /\.zip$/i.test(e.name))
      items.push({
        label: tr("unzip"),
        icon: <FileArchive className={menuIcon} />,
        onSelect: () => setAsk({ kind: "unzip", entry: e }),
        disabled: !!fileJob,
      });
    if (e.kind === "file" && isPackagePath(e.name))
      items.push({
        label: tr("install_this"),
        icon: <PackagePlus className={menuIcon} />,
        onSelect: () => {
          addInstall(addr, "console", [full]);
          setNotice({ tone: "good", text: tr("install_added_name", { name: e.name }), toInstall: true });
        },
      });
    items.push(
      {
        label: tr("rename"),
        icon: <Pencil className={menuIcon} />,
        onSelect: () => setAsk({ kind: "rename", entry: e }),
        separator: items.length > 0,
      },
      { label: tr("fileops_copy"), icon: <Copy className={menuIcon} />, onSelect: () => setAsk({ kind: "copy", entry: e }), disabled: !!fileJob },
      { label: tr("fileops_move"), icon: <FolderInput className={menuIcon} />, onSelect: () => setAsk({ kind: "move", entry: e }), disabled: !!fileJob },
      ...(otherPs4s.length > 0
        ? [{ label: tr("copyto_action"), icon: <MonitorUp className={menuIcon} />, onSelect: () => setAsk({ kind: "copy_to", entries: [e] }) }]
        : []),
      { label: tr("fileops_chmod"), icon: <KeyRound className={menuIcon} />, onSelect: () => setAsk({ kind: "chmod", entry: e }) },
      { label: tr("fileops_properties"), icon: <Info className={menuIcon} />, onSelect: () => setAsk({ kind: "props", entry: e }) },
      {
        label: tr("delete"),
        icon: <Trash2 className={menuIcon} />,
        onSelect: () => void askDelete([e.name]),
        disabled: !!delJob,
        destructive: true,
        separator: true,
      },
    );
    return items;
  };
  const dateFmt = (mtime: number) => {
    if (!mtime) return "";
    return formatDate(mtime * 1000, "datetime", lang);
  };

  // On a phone the toolbar is one sideways-scrolling row: its cut edge fades, so the half button
  // there reads as "more this way".
  const toolbarRef = useRef<HTMLDivElement | null>(null);
  useEdgeFade(toolbarRef, `${listing.state}:${lang}`);

  const ps4Pane = (
    <div className="relative flex flex-col gap-4">
      {confirmDialog}
      {dragOver && (
        <div className="pointer-events-none fixed inset-0 z-30 flex items-center justify-center bg-black/40">
          <div className="surface-panel px-6 py-4 text-base font-semibold">
            {tr("drop_to_upload", { path })}
          </div>
        </div>
      )}

      <div ref={toolbarRef} className="fade-x flex flex-wrap items-center gap-2 max-md:-mx-1 max-md:flex-nowrap max-md:overflow-x-auto max-md:px-1 max-md:pb-1 [&>*]:shrink-0" role="toolbar" aria-label={tr("files_toolbar")}>
        {!phone && (
          <button
            type="button"
            className="chip min-h-9 gap-2 px-4 text-sm"
            aria-pressed={twoPane}
            onClick={() => setTwoPane(!twoPane)}
            data-testid="files-two-pane"
          >
            <Columns2 size={14} aria-hidden />
            {tr("files_this_computer")}
          </button>
        )}
        <Link to="/search" className="chip min-h-9 gap-2 px-4 text-sm text-[var(--color-muted)]" data-testid="files-search">
          <SearchIcon size={14} aria-hidden />
          {tr("files_search_drives")}
        </Link>
        {desktop && (
          <>
            <button type="button" className="chip min-h-9 gap-2 px-4 text-sm font-medium" onClick={() => void pick(false)}>
              <FilePlus size={15} aria-hidden />
              {tr("upload_files_here")}
            </button>
            {inPlace && (
              <button type="button" className="chip min-h-9 gap-2 px-4 text-sm font-medium" onClick={() => void pick(true)}>
                <FolderInput size={15} aria-hidden />
                {tr("upload_folder_here")}
              </button>
            )}
            <button type="button" className="chip min-h-9 gap-2 px-4 text-sm" onClick={() => void chooseArchive()}>
              <FileArchive size={15} aria-hidden />
              {tr("upload_archive_here")}
            </button>
          </>
        )}
        <button type="button" className="chip min-h-9 gap-2 px-4 text-sm" onClick={() => setAsk({ kind: "mkdir" })}>
          <FolderPlus size={15} aria-hidden />
          {tr("new_folder")}
        </button>
        <button type="button" className="chip min-h-9 gap-2 px-4 text-sm" onClick={() => setAsk({ kind: "text" })}>
          <FilePen size={15} aria-hidden />
          {tr("fileops_new_text")}
        </button>
        <button type="button" className="chip min-h-9 gap-2 px-4 text-sm" onClick={() => void load(path)} title={tr("refresh")}>
          <RefreshCw size={15} aria-hidden />
          {tr("refresh")}
        </button>
        <button
          type="button"
          className="chip min-h-9 gap-2 px-4 text-sm"
          onClick={() => void (folderSizes.measuring ? folderSizes.cancel() : folderSizes.measure())}
          title={tr("files_measure_hint")}
          data-testid="files-measure"
        >
          <Ruler size={15} aria-hidden />
          {folderSizes.measuring ? tr("files_measure_stop") : tr("files_measure")}
        </button>
      </div>
      {folderSizes.error ? (
        <p role="alert" className="text-xs text-[var(--color-bad)]">
          {errorText(tr, folderSizes.error)}
        </p>
      ) : null}

      {drives.length > 0 && (
        <div className="flex flex-wrap items-center gap-2" data-testid="files-drives">
          <span className="flex items-center gap-1.5 text-xs text-[var(--color-muted)]">
            <HardDrive size={13} aria-hidden />
            {tr("files_drives")}
          </span>
          {drives.map((d) => {
            const on = path === d.path || path.startsWith(`${d.path}/`);
            return (
              <button
                key={d.path}
                type="button"
                aria-pressed={on}
                onClick={() => setPath(d.path)}
                className="chip min-h-8 gap-1.5 px-3 font-mono text-xs"
                dir="ltr"
                title={tr("free_space", { free: formatBytes(d.free), total: formatBytes(d.total) })}
              >
                {d.name && (
                  <span className="font-sans font-semibold" dir="auto">
                    {d.name}
                  </span>
                )}
                <span className={d.name ? "text-[var(--color-muted)]" : "font-semibold"}>{d.path}</span>
                <span className="text-[var(--color-muted)]">· {formatBytes(d.free)}</span>
              </button>
            );
          })}
        </div>
      )}

      <div className="flex min-h-11 flex-wrap items-center gap-1 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] py-1 ps-1.5 pe-4 shadow-[var(--edge-highlight),var(--shadow-1)]">
        <button
          type="button"
          onClick={() => setPath(parent(path))}
          disabled={path === "/"}
          aria-label={tr("up_one_level")}
          title={tr("up_one_level")}
          className="grid h-8 w-8 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)] disabled:opacity-35"
        >
          <ArrowUp size={15} aria-hidden />
        </button>
        <nav aria-label={tr("files_location")} className="flex min-w-0 flex-1 flex-wrap items-center gap-0.5 text-sm" dir="ltr">
          {crumbs(path).map((c, i, all) => (
            <span key={c.path} className="flex items-center gap-0.5">
              {i > 1 && <ChevronRight className="h-3.5 w-3.5 text-[var(--color-muted)]" aria-hidden />}
              <button
                type="button"
                onClick={() => setPath(c.path)}
                aria-current={i === all.length - 1 ? "location" : undefined}
                aria-label={i === 0 ? tr("files_root") : undefined}
                className={clsx(
                  "rounded-full px-2 py-0.5 font-mono hover:bg-[var(--color-surface-3)]",
                  i === all.length - 1 && "font-semibold",
                )}
              >
                {i === 0 ? <House size={14} aria-hidden className="text-[var(--color-muted)]" /> : c.name}
                {drives.find((d) => d.path === c.path)?.name && (
                  <span className="ms-1.5 font-sans text-xs font-normal text-[var(--color-muted)]" dir="auto">
                    {drives.find((d) => d.path === c.path)?.name}
                  </span>
                )}
              </button>
            </span>
          ))}
        </nav>
        {space && (
          <span className="ms-auto text-xs text-[var(--color-muted)]">
            {tr("free_space", { free: formatBytes(space.free), total: formatBytes(space.total) })}
          </span>
        )}
        {path !== "/" && (folderSaved || savedFolders.length < SAVED_FOLDERS_MAX) && (
          <button
            type="button"
            onClick={() => setSavedFolders(toggleSavedFolder(path))}
            aria-pressed={folderSaved}
            aria-label={tr(folderSaved ? "files_folder_unsave" : "files_folder_save")}
            title={tr(folderSaved ? "files_folder_unsave" : "files_folder_save")}
            className={clsx(
              "grid h-8 w-8 place-items-center rounded-full hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]",
              folderSaved ? "text-[var(--color-accent-bright)]" : "text-[var(--color-muted)]",
              !space && "ms-auto",
            )}
            data-testid="files-folder-save"
          >
            <Star size={15} fill={folderSaved ? "currentColor" : "none"} aria-hidden />
          </button>
        )}
        {recent.filter((r) => r !== path).length > 0 && (
          <OverflowMenu
            ariaLabel={tr("files_recent_tooltip")}
            buttonTitle={tr("files_recent_tooltip")}
            align="right"
            size="sm"
            triggerVariant="ghost"
            triggerLabel={tr("files_recent")}
            triggerIcon={<History size={12} aria-hidden />}
            triggerClassName={space || path !== "/" ? "ms-1" : "ms-auto"}
            items={recent
              .filter((r) => r !== path)
              .map((r) => ({ label: r, onSelect: () => setPath(r), icon: <Folder size={13} aria-hidden /> }))}
          />
        )}
      </div>

      {savedFolders.length > 0 && (
        <div className="flex flex-wrap gap-1.5" data-testid="files-saved-folders">
          {savedFolders.map((f) => (
            <button
              key={f}
              type="button"
              className="chip max-w-full min-h-9 gap-1.5 px-3 text-xs"
              aria-pressed={f === path}
              onClick={() => setPath(f)}
              title={f}
            >
              <Star size={13} className="shrink-0" aria-hidden />
              <span className="min-w-0 truncate" dir="ltr">
                {f}
              </span>
            </button>
          ))}
        </div>
      )}

      {desktop ? (
        (!phone || !inPlace) && <p className="text-xs text-[var(--color-muted)]">{tr(phone ? "picked_copy_hint" : "upload_drop_hint")}</p>
      ) : (
        <Card>
          <BrowserPick folder onStaged={(st) => void upload(st.root ? [st.root] : st.paths)} />
          <details className="mt-3">
            <summary className="cursor-pointer text-xs text-[var(--color-muted)]">{tr("browser_pick_by_path")}</summary>
            <div className="mt-2">
              <UploadByPath onUpload={(p) => void upload([p])} onArchive={askArchive} />
            </div>
          </details>
        </Card>
      )}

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
            if (pasteBatch.current) {
              if (outcome === "done") {
                void pasteNext();
                return;
              }
              pasteBatch.current = null;
            }
            const name = fileJob.name;
            const op = fileJob.op;
            const keys = {
              copy: ["fileops_copied_name", "fileops_copy_failed"],
              move: ["fileops_moved_name", "fileops_move_failed"],
              extract: ["unzip_done_name", "unzip_failed"],
            }[op];
            if (outcome === "done" && leftNote.current) leftNote.current = false;
            else if (outcome === "done") setNotice({ tone: "good", text: tr(keys[0], { name }) });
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
                {!download.error && !download.finished && (
                  <RateFigures
                    id={download.path}
                    done={download.done}
                    total={download.total}
                    prefix=" · "
                    className="text-[var(--color-muted)]"
                  />
                )}
              </span>
              <span className="flex gap-2">
                {download.finished && !download.error && canShowInFolder() && (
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

      {picked.length > 0 && (
        <SelectionBar
          barLabel={tr("files_selection")}
          countLabel={tr("files_selected_count", { count: picked.length })}
          clearLabel={tr("files_clear_selection")}
          onClear={() => setSelected(new Set())}
          actions={selectionActions}
        />
      )}
      {clip && (
        <div
          role="status"
          className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-2 text-sm"
        >
          <span className="min-w-0 flex-1">
            {tr(clip.op === "cut" ? "files_clip_cut" : "files_clip_copy", { count: clip.names.length })}
          </span>
          <Button size="sm" onClick={paste} disabled={!canPaste} leftIcon={<ClipboardPaste className="h-4 w-4" aria-hidden />}>
            {tr("files_paste_here")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setClip(null)}>
            {tr("cancel")}
          </Button>
        </div>
      )}

      <section className="flex flex-col gap-2 max-md:mb-28" aria-label={tr("files_list")}>
        {listing.state === "loading" && (
          <p className="flex items-center gap-2 p-4 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
        {listing.state === "error" && (
          <div className="p-3">
            <ErrorCard
              error={listing.error}
              onRetry={() => void load(path)}
              action={
                listing.connection ? (
                  <Link to="/connection" className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                    {tr("open_connection")}
                  </Link>
                ) : undefined
              }
            />
          </div>
        )}
        {listing.state === "ok" && entries.length === 0 && (
          <div className="p-3">
            <EmptyState icon={Folder} title={tr("folder_empty")} />
          </div>
        )}
        {listing.state === "ok" && entries.length > 0 && (
          <div className="flex flex-wrap items-center gap-3 px-3 text-xs text-[var(--color-muted)] sm:px-4">
            <input
              type="checkbox"
              className="h-4 w-4 shrink-0"
              checked={allSelected}
              ref={(el) => {
                if (el) el.indeterminate = picked.length > 0 && !allSelected;
              }}
              onChange={() => setSelected(allSelected ? new Set() : new Set(names))}
              aria-label={tr("files_select_all")}
            />
            <span className="shrink-0 whitespace-nowrap">{tr("files_items_count", { count: entries.length })}</span>
            <span className="ms-auto flex flex-wrap items-center gap-1.5">
              <SortHeader label={tr("files_col_name")} col="name" sort={sort} onSort={changeSort} />
              <SortHeader label={tr("files_col_size")} col="size" sort={sort} onSort={changeSort} />
              <SortHeader label={tr("files_col_date")} col="date" sort={sort} onSort={changeSort} />
            </span>
          </div>
        )}
        {listing.state === "ok" && entries.length > 0 && (
          // What a row shows goes by the list's own width (@container), not the window's: beside
          // the sidebar in a narrow window the list is as narrow as a phone's.
          <ul className="@container flex flex-col gap-1.5">
            {entries.map((e) => {
              const full = join(path, e.name);
              const Icon = e.kind === "dir" ? Folder : e.kind === "link" ? Link2 : FileIcon;
              const opens = e.kind !== "file";
              const isPicked = selectedHere.has(e.name);
              return (
                <li
                  key={e.name}
                  data-selected={isPicked || undefined}
                  onDoubleClick={(ev) => {
                    if (e.kind !== "file" || !isPayloadName(e.name)) return;
                    // Not a double click on the row's own controls (or in its menu).
                    if ((ev.target as Element).closest('button, a, input, [role="menu"]')) return;
                    void askRun(e);
                  }}
                  className={clsx(
                    "flex items-center gap-3 rounded-[var(--radius-card)] border px-3 py-2 sm:px-4",
                    isPicked
                      ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]"
                      : "border-[var(--glass-edge)] bg-[var(--color-surface-raised)] hover:bg-[var(--color-float)]",
                  )}
                >
                  <input
                    type="checkbox"
                    className="h-4 w-4 shrink-0"
                    checked={isPicked}
                    onClick={(ev) => clickBox(e.name, ev)}
                    onChange={() => undefined}
                    aria-label={tr("files_select_name", { name: e.name })}
                  />
                  <Icon
                    className={clsx(
                      "h-5 w-5 shrink-0",
                      e.kind === "dir" ? "text-[var(--color-accent-bright)]" : "text-[var(--color-muted)]",
                    )}
                    aria-hidden
                  />
                  {/* A narrow list has room for two lines of a name, and no room to tell
                      "CUSA12345-Long…" from the next one in one. */}
                  <div className="min-w-0 flex-1">
                    {opens ? (
                      <button
                        type="button"
                        onClick={() => setPath(full)}
                        className="block max-w-full truncate text-start text-sm font-medium hover:underline @max-md:line-clamp-2 @max-md:whitespace-normal @max-md:[overflow-wrap:anywhere]"
                        dir="auto"
                      >
                        {e.name}
                      </button>
                    ) : (
                      <span className="block truncate text-sm @max-md:line-clamp-2 @max-md:whitespace-normal @max-md:[overflow-wrap:anywhere]" dir="auto">
                        {e.name}
                      </span>
                    )}
                    <span className="block text-xs text-[var(--color-muted)] @md:hidden">
                      {sizeText(e)}
                    </span>
                  </div>
                  <span className="w-24 shrink-0 text-end text-xs text-[var(--color-muted)] @max-md:hidden" dir="ltr">
                    {sizeText(e)}
                  </span>
                  <span className="w-44 shrink-0 truncate text-xs text-[var(--color-muted)] @max-2xl:hidden">
                    {dateFmt(e.mtime)}
                  </span>
                  <div className="flex w-20 shrink-0 items-center justify-end @max-md:w-auto">
                    {e.kind === "file" && /\.zip$/i.test(e.name) && (
                      <Button
                        variant="ghost"
                        className="px-2 @max-md:hidden"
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
                        className="px-2 @max-md:hidden"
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
                    <OverflowMenu
                      items={rowMenu(e)}
                      ariaLabel={tr("fileops_more_name", { name: e.name })}
                      buttonTitle={tr("fileops_more")}
                      align="right"
                    />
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
      {ask?.kind === "copy_to" && otherPs4s.length > 0 && (
        <CopyToPs4Dialog
          addr={addr}
          dir={path}
          entries={ask.entries}
          others={otherPs4s}
          onClose={() => setAsk(null)}
          onStarted={(name) => {
            setAsk(null);
            setNotice({ tone: "good", text: tr("copyto_started", { name }), toTransfers: true });
          }}
        />
      )}
      {(ask?.kind === "copy" || ask?.kind === "move") && (
        <CopyMoveDialog
          addr={addr}
          dir={path}
          entry={ask.entry}
          op={ask.kind}
          places={[...new Set([...drives.map((d) => d.path), ...savedFolders, ...recent])]}
          placeName={(p) => drives.find((d) => d.path === p)?.name}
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
      {ask?.kind === "props" && <PropertiesDialog dir={path} entry={ask.entry} lang={lang} addr={addr} onClose={() => setAsk(null)} />}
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
  if (!twoPane) return ps4Pane;
  return (
    <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.35fr)]">
      <LocalPane dest={path} onUpload={(paths) => void upload(paths)} />
      {ps4Pane}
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
      <BrowseEngine kind="any" onPick={setValue} />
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

/** A column's title that sorts the list by it; a second click turns the order around. */
function SortHeader({
  label,
  col,
  sort,
  onSort,
  className,
}: {
  label: string;
  col: SortKey;
  sort: SortOrder;
  onSort: (key: SortKey) => void;
  className?: string;
}) {
  const active = sort.key === col;
  const Arrow = sort.dir === "asc" ? ArrowUp : ArrowDown;
  return (
    <span className={clsx("flex shrink-0", className)}>
      <button
        type="button"
        onClick={() => onSort(col)}
        aria-pressed={active}
        className="chip min-h-7 gap-1 px-3 text-xs"
      >
        {label}
        {active && <Arrow className="h-3 w-3" aria-hidden />}
      </button>
    </span>
  );
}
