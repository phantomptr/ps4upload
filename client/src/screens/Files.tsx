import { useCallback, useEffect, useMemo, useRef, useState, type DragEvent, type FormEvent, type MouseEvent } from "react";
import { Link, useSearchParams } from "react-router";
import { takeOpenedArchives, useOpenedArchives } from "../layout/OpenedWithApp";
import { canBrowsePhone } from "../lib/androidStorage";
import clsx from "clsx";
import {
  Archive,
  ArrowDown,
  ArrowUp,
  ChartPie,
  ChevronRight,
  ClipboardCopy,
  ClipboardPaste,
  Eye,
  Copy,
  Download,
  File as FileIcon,
  FileArchive,
  Folder,
  FolderInput,
  FolderOpen,
  FolderSync,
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
  Scissors,
  Search as SearchIcon,
  Trash2,
  X, Tags } from "lucide-react";
import {
  EngineError,
  cancelJob,
  copyPath,
  deletePath,
  downloadUrl,
  freeSpace,
  getVolumes,
  listDir,
  JOB_LOOK_FAILURES,
  listJobs,
  pathGone,
  makeDir,
  movePath,
  renamePath,
  type FreeSpace,
  type FsEntry,
} from "../api/engine";
import { namedDrive } from "../lib/driveNames";
import { driveRows, type DriveRow } from "../lib/drives";
import { loadRecent, openedFolder, saveRecent, type OpenedFolder } from "../lib/recentPaths";
import { useSystemRead } from "../lib/useSystemRead";
import { readSavedFolders, SAVED_FOLDERS_MAX, toggleSavedFolder } from "../lib/savedFolders";
import { SHARED_EVENT } from "../lib/sharedPrefs";
import { BrowseEngine } from "../components/BrowseEngine";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useMeshDriveShortcuts } from "./MeshDrive/useMeshDriveShortcuts";
import { Button, EmptyState, ErrorCard, OverflowMenu, RateFigures, useConfirm, type OverflowMenuItem } from "../components";
import { useBrowserPick } from "../components/BrowserPick";
import { ArchiveDialog, startArchiveUpload, type ArchiveAsk } from "../components/ArchiveDialog";
import { FilePreview } from "../components/FilePreview";
import { FilesViewFrame } from "../components/FilesViewFrame";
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
import { isArchivePath } from "../lib/archive";
import { writeClipboard } from "../lib/clipboard";
import { previewOf, type Preview } from "../lib/filePreview";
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
import { droppedEntries, groupDropped } from "../lib/droppedFiles";
import { useEdgeFade } from "../lib/edgeFade";
import { errorText, failedWith, needsConnection, withDetails } from "../lib/errorText";
import { formatBytes, percent } from "../lib/format";
import { isPhoneApp, releaseCopy } from "../lib/pickedFiles";
import { crumbs, join, localBaseName, normalize, parent, touchesFolder, validName, typedPath } from "../lib/ps4Path";
import { isPackagePath } from "../lib/install";
import { isInstallPath } from "../lib/pkgParts";
import { usePayloadsStore } from "../lib/payloads";
import { isHelperName, isPayloadName, runPayload, RunRefused } from "../lib/runPayload";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { errorWords, onActivityFinished, setStopper, track, useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { consoleInstallOrder, withoutLaterParts } from "../lib/consoleInstallOrder";
import { useLangStore, useTr } from "../state/lang";
import { useSettings } from "../state/settings";
import { useSelectedConsole } from "../state/selectedConsole";
import { pushNotice } from "../state/toasts";
import { uploadTo } from "../state/uploadTo";
import { useUploadElsewhere } from "../components/UploadElsewhereDialog";
import { filesPathKey, parseFilesView } from "../lib/filesViews";
import { DiskUsagePanel } from "./DiskUsage";
import { SearchPanel, type SearchRequest } from "./Search";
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
import { FilesToolbar } from "./files/FilesToolbar";
import { SnapshotsPanel, type SnapshotPrefill } from "./files/Snapshots";
import { SelectionBar, type SelectionAction } from "./files/SelectionBar";
import { LinkToFolderDialog } from "./files/LinkToFolder";
import { RenameFromTitleDialog } from "./files/RenameFromTitleDialog";
import { useFolderSizes } from "../lib/useFolderSizes";
import { formatDate } from "../lib/formatDate";

const PAGE = 200;
const JOB_POLL_MS = 700;
const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

const SORT_KEY = "ps4upload.files.sort";
const MAC = typeof navigator !== "undefined" && /Macintosh|Mac OS X/.test(navigator.userAgent);

type Listing =
  | { state: "loading" }
  | { state: "error"; error: unknown; connection: boolean }
  | { state: "ok"; entries: FsEntry[]; more: boolean; loadingMore: boolean };

type Ask =
  | { kind: "mkdir" }
  | { kind: "by_path" }
  | { kind: "text" }
  | { kind: "rename"; entry: FsEntry }
  | { kind: "rename_title"; entry: FsEntry }
  | { kind: "link" }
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
  /** The PS4 went silent: it goes on when that answers again. */
  waiting?: boolean;
  error?: string;
}

type Notice = { tone: "good" | "bad"; text: string; toTransfers?: boolean; toInstall?: boolean };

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
          <FilesViews key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

/** The listing, and the views Files opens over it (`?view=`): finding files by name, what takes
 *  the space, and the snapshots kept on the PS4. The listing stays as it was left underneath, and so does a search. */
function FilesViews({ addr }: { addr: string }) {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const view = parseFilesView(params.get("view"));
  const [searched, setSearched] = useState(view === "search");
  /** What the toolbar's field asked for: the search runs it. */
  const [request, setRequest] = useState<SearchRequest | null>(null);
  const search = (pattern: string, folder: string) => {
    setRequest((cur) => ({ n: (cur?.n ?? 0) + 1, pattern, folder }));
    setParams((p) => {
      const q = new URLSearchParams(p);
      q.set("view", "search");
      return q;
    });
  };
  useEffect(() => {
    if (view === "search") setSearched(true);
  }, [view]);
  // What "Snapshot…" asked to copy: the snapshots view fills its form with it.
  const [prefill, setPrefill] = useState<SnapshotPrefill | null>(null);
  const openSnapshots = () =>
    setParams((p) => {
      const q = new URLSearchParams(p);
      q.set("view", "snapshots");
      return q;
    });
  const snapshotOf = (paths: string[]) => {
    if (paths.length === 0) return;
    setPrefill((cur) => ({ n: (cur?.n ?? 0) + 1, paths }));
    openSnapshots();
  };
  const back = () =>
    setParams((p) => {
      const q = new URLSearchParams(p);
      q.delete("view");
      return q;
    });
  return (
    <>
      {(searched || view === "search") && (
        <div hidden={view !== "search"}>
          <FilesViewFrame icon={SearchIcon} title={tr("nav_search")} description={tr("search_intro")} backLabel={tr("fs_view_back")} onBack={back}>
            <SearchPanel addr={addr} request={request} />
          </FilesViewFrame>
        </div>
      )}
      {view === "space" && (
        <FilesViewFrame icon={ChartPie} title={tr("nav_disk_usage")} description={tr("du_intro")} backLabel={tr("fs_view_back")} onBack={back}>
          <DiskUsagePanel addr={addr} />
        </FilesViewFrame>
      )}
      {view === "snapshots" && (
        <FilesViewFrame
          icon={Archive}
          title={tr("snap_title")}
          description={`${tr("snap_desc")} ${tr("np_untested")}`}
          backLabel={tr("fs_view_back")}
          onBack={back}
        >
          <SnapshotsPanel addr={addr} prefill={prefill} />
        </FilesViewFrame>
      )}
      <div hidden={view !== null}>
        <Browser addr={addr} shown={view === null} onSearch={search} onSnapshot={snapshotOf} onSnapshots={openSnapshots} />
      </div>
    </>
  );
}

function Browser({
  addr,
  shown,
  onSearch,
  onSnapshot,
  onSnapshots,
}: {
  addr: string;
  shown: boolean;
  onSearch: (pattern: string, folder: string) => void;
  onSnapshot: (paths: string[]) => void;
  onSnapshots: () => void;
}) {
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
        (safeGetItem(filesPathKey(addr)) ?? "/"),
    ),
  );
  const [listing, setListing] = useState<Listing>({ state: "loading" });
  const [space, setSpace] = useState<FreeSpace | null>(null);
  const [drives, setDrives] = useState<DriveRow[]>([]);
  const meshDrives = useMeshDriveShortcuts(addr, useConsoleRuntime(addr).light === "up");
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
  /** The path being typed in the location bar; null while it shows the folders. */
  const [typing, setTyping] = useState<string | null>(null);
  const [previewing, setPreviewing] = useState<{ path: string; preview: Preview } | null>(null);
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
  const { confirm, ask: askThree, dialog: confirmDialog } = useConfirm();
  const systemRead = useSystemRead();
  const elsewhere = useUploadElsewhere();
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
  const lastOpened = useRef<OpenedFolder | null>(null);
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
    safeSetItem(filesPathKey(addr), n);
    const { list, last } = openedFolder(loadRecent(addr), n, lastOpened.current);
    lastOpened.current = last;
    saveRecent(addr, list);
    setRecent(list);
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

  // An upload into this folder has ended (whoever started it here): the list shows what is there now.
  // Quietly: what is on screen stays until the new list is in, as far down as it was read, and a
  // read that fails changes nothing.
  const onScreen = useRef<{ state: Listing["state"]; count: number }>({ state: "loading", count: 0 });
  onScreen.current = { state: listing.state, count: listing.state === "ok" ? listing.entries.length : 0 };
  const reloadQuietly = useCallback(async () => {
    const p = pathRef.current;
    const seq = ++loadSeq.current;
    const current = () => loadSeq.current === seq && pathRef.current === p;
    try {
      const entries: FsEntry[] = [];
      let more: boolean;
      const want = onScreen.current.count;
      do {
        const res = await listDir(addr, p, entries.length, PAGE);
        if (!current()) return;
        entries.push(...res.entries);
        more = res.more && res.entries.length > 0;
      } while (more && entries.length < want);
      setListing({ state: "ok", entries, more, loadingMore: false });
      const fs = await freeSpace(addr, p);
      if (current()) setSpace(fs.total > 0 ? fs : null);
    } catch {
      if (!current()) return;
      // The list on screen stays, and Refresh says what is wrong. With none on screen yet, this took
      // the place of the read that was to bring it: that one runs again.
      if (onScreen.current.state === "loading") void load(p);
      else setListing((l) => (l.state === "ok" && l.loadingMore ? { ...l, loadingMore: false } : l));
    }
  }, [addr, load]);
  useEffect(
    () =>
      onActivityFinished((e) => {
        if (e.addr === addr && (e.kind === "upload" || e.kind === "extract") && touchesFolder(e.detail, pathRef.current)) void reloadQuietly();
      }),
    [addr, reloadQuietly],
  );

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
      const dest = pathRef.current;
      // The list on screen may be its first page only, or still on its way: the whole folder is
      // read then.
      const here = listedRef.current.path === dest && listedRef.current.whole ? listedRef.current.names : undefined;
      const said = await uploadTo({ addr, dest, sources: all, here, confirm, ask: askThree, elsewhere: elsewhere.pick, tr });
      if (said) setNotice(said);
    },
    [addr, tr, confirm, askThree, elsewhere.pick],
  );

  // Files dropped on the window (desktop app): their paths become uploads into this folder.
  useEffect(() => {
    if (!desktop || !shown) return;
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
  }, [desktop, shown, upload]);

  // In a browser: picked with its own file window or dropped on the page, sent to the engine first.
  const picker = useBrowserPick({ folder: true, onStaged: (st) => void upload(st.root ? [st.root] : st.paths) });
  const pageDrop = desktop
    ? {}
    : {
        onDragOver: (e: DragEvent) => {
          if (!e.dataTransfer.types.includes("Files")) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = "copy";
          setDragOver(true);
        },
        onDragLeave: (e: DragEvent) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDragOver(false);
        },
        onDrop: (e: DragEvent) => {
          if (!e.dataTransfer.types.includes("Files")) return;
          e.preventDefault();
          setDragOver(false);
          void groupDropped(droppedEntries(e.dataTransfer))
            .then(picker.send)
            .catch((err: unknown) => setNotice({ tone: "bad", text: errorText(tr, err) }));
        },
      };
  /** What there is to know about adding here, under the list. */
  const addHint = !desktop ? tr("browser_pick_hint") : !phone ? tr("upload_drop_hint") : inPlace ? "" : tr("picked_copy_hint");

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

  const startArchive = async (ask: ArchiveAsk, password: string, excludes: string[]) => {
    await startArchiveUpload(addr, ask, password, excludes);
    setArchive(null);
    setNotice({ tone: "good", text: tr("archive_added", { name: localBaseName(ask.src) }), toTransfers: true });
  };

  // ------------------------------------------------------------ delete job

  useEffect(() => {
    if (!delJob) return;
    let stopped = false;
    let failures = 0;
    const id = delJob.id;
    const tick = async () => {
      try {
        const jobs = await listJobs(addr);
        const job = jobs.find((j) => j.id === id);
        const batchNow = delBatch.current;
        const gonePath = batchNow ? join(batchNow.dir, batchNow.current) : null;
        // No longer listed (the helper was restarted): over only when the file is gone too.
        const unknown = !job && gonePath !== null && !(await pathGone(addr, gonePath));
        if (stopped) return;
        failures = 0;
        const over = !job || ["done", "failed", "cancelled"].includes(job.state);
        if (!over) {
          setDelJob((d) => (d && d.id === id ? { ...d, done: job.done, total: job.total } : d));
          timer = setTimeout(tick, JOB_POLL_MS);
          return;
        }
        const batch = delBatch.current;
        if (!unknown && job?.state !== "failed" && job?.state !== "cancelled" && batch && batch.rest.length > 0) {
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
        } else if (unknown) {
          setNotice({ tone: "bad", text: tr("err_job_unknown") });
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
        // One missed answer is no end: the delete goes on there.
        if (++failures < JOB_LOOK_FAILURES) {
          timer = setTimeout(tick, JOB_POLL_MS);
          return;
        }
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
    if (!(await systemRead.ok(src))) return;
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
        (waiting) => setDownload((d) => (d ? { ...d, waiting } : d)),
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
  const pickedPkgs = picked.filter((e) => e.kind === "file" && isInstallPath(e.name));
  const allSelected = entries.length > 0 && picked.length === entries.length;

  const openEntry = (e: FsEntry) => {
    if (e.kind !== "file") setPath(join(path, e.name));
  };

  /** These packages go on the install list. Of a package in parts only the first one does: it brings
   *  the others. */
  const install = async (names: string[]) => {
    const go = await withoutLaterParts(addr, path, names, entries);
    if (go.length === 0) {
      setNotice({ tone: "bad", text: tr("pkg_part_later") });
      return;
    }
    setNotice({
      tone: "good",
      text: go.length === 1 ? tr("install_added_name", { name: go[0] }) : tr("install_added_count", { count: go.length }),
      toInstall: true,
    });
    addInstall(addr, "console", await consoleInstallOrder(addr, go.map((n) => join(path, n))));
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
  const browserDownload = async (e: FsEntry) => {
    if (!(await systemRead.ok(join(path, e.name)))) return;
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
  // Not under one of Files' views: its keys are not for a list that is not on screen.
  useEffect(() => {
    if (!shown) return;
    const fn = (ev: KeyboardEvent) => keyRef.current(ev);
    window.addEventListener("keydown", fn);
    return () => window.removeEventListener("keydown", fn);
  }, [shown]);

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
            onClick: () => (desktop ? void saveFile(onlyOne) : void browserDownload(onlyOne)),
            disabled: desktop && !!download && !download.finished,
          },
        ]
      : []),
    ...(onlyOne ? [{ label: tr("rename"), icon: Pencil, onClick: () => setAsk({ kind: "rename", entry: onlyOne }) }] : []),
    // Every picked package goes on the install list: games first, then updates, then add-ons.
    ...(pickedPkgs.length > 0
      ? [
          {
            label: tr("files_install_picked", { count: pickedPkgs.length }),
            icon: PackagePlus,
            onClick: () => void install(pickedPkgs.map((e) => e.name)),
          },
        ]
      : []),
    { label: tr("fileops_copy"), icon: Copy, onClick: () => toClip("copy", pickedNames) },
    ...(otherPs4s.length > 0 && picked.length > 0
      ? [{ label: tr("copyto_action"), icon: MonitorUp, onClick: () => setAsk({ kind: "copy_to", entries: picked }) }]
      : []),
    { label: tr("files_cut"), icon: Scissors, onClick: () => toClip("cut", pickedNames) },
    { label: tr("snap_action"), icon: Archive, onClick: () => onSnapshot(pickedNames.map((n) => join(path, n))) },
    { label: tr("delete"), icon: Trash2, onClick: () => void askDelete(pickedNames), disabled: !!delJob, danger: true },
  ];

  const copyPathOf = async (full: string) => {
    const ok = await writeClipboard(full);
    pushNotice(ok ? "success" : "warn", ok ? tr("logs_copied") : tr("logs_copy_failed"));
  };
  const menuIcon = "h-3.5 w-3.5";
  const rowMenu = (e: FsEntry): OverflowMenuItem[] => {
    const full = join(path, e.name);
    const items: OverflowMenuItem[] = [];
    if (e.kind !== "file") items.push({ label: tr("files_open"), icon: <FolderOpen className={menuIcon} />, onSelect: () => openEntry(e) });
    items.push({
      label: tr("download"),
      icon: <Download className={menuIcon} />,
      onSelect: () => (desktop ? void saveFile(e) : void browserDownload(e)),
      disabled: desktop && !!download && !download.finished,
    });
    const look = e.kind === "file" ? previewOf(e.name, e.size) : null;
    if (look)
      items.push({
        label: tr("files_preview"),
        icon: <Eye className={menuIcon} />,
        onSelect: () => void systemRead.ok(full).then((ok) => ok && setPreviewing({ path: full, preview: look })),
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
    if (e.kind === "file" && isInstallPath(e.name))
      items.push({
        label: tr("install_this"),
        icon: <PackagePlus className={menuIcon} />,
        onSelect: () => void install([e.name]),
      });
    items.push(
      {
        label: tr("rename"),
        icon: <Pencil className={menuIcon} />,
        onSelect: () => setAsk({ kind: "rename", entry: e }),
        separator: items.length > 0,
      },
      ...(e.kind === "file" && isPackagePath(e.name)
        ? [{ label: tr("fs_rename_from_title"), icon: <Tags className={menuIcon} />, onSelect: () => setAsk({ kind: "rename_title", entry: e }) }]
        : []),
      { label: tr("fileops_copy"), icon: <Copy className={menuIcon} />, onSelect: () => setAsk({ kind: "copy", entry: e }), disabled: !!fileJob },
      { label: tr("fileops_move"), icon: <FolderInput className={menuIcon} />, onSelect: () => setAsk({ kind: "move", entry: e }), disabled: !!fileJob },
      ...(otherPs4s.length > 0
        ? [{ label: tr("copyto_action"), icon: <MonitorUp className={menuIcon} />, onSelect: () => setAsk({ kind: "copy_to", entries: [e] }) }]
        : []),
      { label: tr("snap_action"), icon: <Archive className={menuIcon} />, onSelect: () => onSnapshot([full]) },
      { label: tr("fileops_chmod"), icon: <KeyRound className={menuIcon} />, onSelect: () => setAsk({ kind: "chmod", entry: e }) },
      { label: tr("files_copy_path"), icon: <ClipboardCopy className={menuIcon} />, onSelect: () => void copyPathOf(full) },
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

  // On a phone the places are one sideways-scrolling row: its cut edge fades, so the half button
  // there reads as "more this way".
  const placesRef = useRef<HTMLDivElement | null>(null);
  useEdgeFade(placesRef, `${drives.length}:${savedFolders.length}:${meshDrives.length}:${lang}`);

  const ps4Pane = (
    <div className="relative flex flex-col gap-3 md:gap-4" {...pageDrop}>
      {confirmDialog}
      {elsewhere.dialog}
      {systemRead.dialog}
      {previewing && <FilePreview addr={addr} {...previewing} onClose={() => setPreviewing(null)} />}
      {dragOver && (
        <div className="pointer-events-none fixed inset-0 z-30 flex items-center justify-center bg-black/40">
          <div className="surface-panel px-6 py-4 text-base font-semibold">
            {tr("drop_to_upload", { path })}
          </div>
        </div>
      )}

      <FilesToolbar
        path={path}
        adding={picker.busy}
        onSearch={(pattern) => onSearch(pattern, path)}
        onAddFiles={() => (desktop ? void pick(false) : picker.pickFiles())}
        onAddFolder={!desktop ? picker.pickFolder : inPlace ? () => void pick(true) : undefined}
        onAddArchive={desktop ? () => void chooseArchive() : undefined}
        onAddByPath={desktop ? undefined : () => setAsk({ kind: "by_path" })}
        onAddLink={() => setAsk({ kind: "link" })}
        onNewFolder={() => setAsk({ kind: "mkdir" })}
        onNewText={() => setAsk({ kind: "text" })}
        onRefresh={() => void load(path)}
        loading={listing.state === "loading"}
        twoPane={phone ? undefined : { on: twoPane, set: setTwoPane }}
        measuring={folderSizes.measuring}
        onMeasure={() => void (folderSizes.measuring ? folderSizes.cancel() : folderSizes.measure())}
        onSnapshot={() => onSnapshot([path])}
        onSnapshots={onSnapshots}
      />
      {!desktop && picker.inputs}
      {folderSizes.error ? (
        <p role="alert" className="text-xs text-[var(--color-bad)]">
          {errorText(tr, folderSizes.error)}
        </p>
      ) : null}

      {/* Where to go in one press: one line that scrolls sideways on a phone, so the list is not
          pushed down by it. */}
      {drives.length + savedFolders.length + meshDrives.length > 0 && (
        <div
          ref={placesRef}
          className="fade-x flex flex-wrap items-center gap-2 max-md:-mx-1 max-md:flex-nowrap max-md:overflow-x-auto max-md:px-1 max-md:pb-0.5 [&>*]:shrink-0"
          data-testid="files-drives"
        >
          <span className="flex items-center gap-1.5 text-xs text-[var(--color-muted)] max-md:sr-only">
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
          {meshDrives.map((d) => (
            <button
              key={`mesh:${d.id}`}
              type="button"
              className="chip max-w-64 min-h-8 gap-1.5 px-3 text-xs"
              aria-pressed={path === d.hub || path.startsWith(`${d.hub}/`)}
              onClick={() => setPath(d.hub)}
              title={tr("fs_mesh_drive_shortcut", { name: d.name, path: d.hub })}
            >
              <FolderSync size={13} className="shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
              <span className="min-w-0 truncate" dir="auto">
                {d.name}
              </span>
            </button>
          ))}
          {savedFolders.map((f) => (
            <button
              key={f}
              type="button"
              className="chip max-w-64 min-h-8 gap-1.5 px-3 text-xs"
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
        <nav
          aria-label={tr("files_location")}
          className={clsx("flex min-w-0 flex-1 flex-wrap items-center gap-0.5 text-sm", typing !== null && "hidden")}
          dir="ltr"
        >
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
        {typing === null ? (
          <button
            type="button"
            onClick={() => setTyping(path)}
            aria-label={tr("files_go_to_path")}
            title={tr("files_go_to_path")}
            data-testid="files-go-to"
            className="grid h-8 w-8 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]"
          >
            <Pencil size={14} aria-hidden />
          </button>
        ) : (
          <form
            className="flex min-w-0 flex-1 items-center gap-1"
            onSubmit={(e) => {
              e.preventDefault();
              const to = typedPath(typing);
              if (to) setPath(to);
              else if (typing.trim()) setNotice({ tone: "bad", text: tr("fs_go_to_path_bad", undefined, "That isn't a folder on the PS4. Type it like /data/pkg.") });
              setTyping(null);
            }}
          >
            <datalist id="files-path-suggestions">
              {[...new Set([...recent, ...savedFolders, ...drives.map((d) => d.path)])]
                .filter((p) => p !== path)
                .map((p) => (
                  <option key={p} value={p} />
                ))}
            </datalist>
            <input
              autoFocus
              list="files-path-suggestions"
              value={typing}
              onChange={(e) => setTyping(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setTyping(null);
              }}
              onBlur={(e) => {
                // The Go button is part of the form: a press on it is not leaving.
                if (!e.currentTarget.form?.contains(e.relatedTarget)) setTyping(null);
              }}
              aria-label={tr("files_go_to_path")}
              className="min-w-0 flex-1 rounded-full bg-[var(--color-surface-3)] px-3 py-1 font-mono text-sm"
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              dir="ltr"
            />
            <button type="submit" className="grid h-8 w-8 shrink-0 place-items-center rounded-full hover:bg-[var(--color-surface-3)]" aria-label={tr("files_open")}>
              <ChevronRight size={15} aria-hidden className="rtl:rotate-180" />
            </button>
          </form>
        )}
        {space && (
          // Not on a phone: there it squeezed the path until its names broke, and the drives above say it.
          <span className="ms-auto hidden shrink-0 text-xs text-[var(--color-muted)] sm:inline" data-testid="files-space">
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

      {!desktop && picker.status}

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
              <Link to="/tasks?view=now" className="font-medium underline underline-offset-2">
                {tr("open_transfers")}
              </Link>
            )}
            {notice.toInstall && (
              <Link to="/send" className="font-medium underline underline-offset-2">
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
            {download.waiting && !download.finished && (
              <p role="status" className="text-[var(--color-muted)]">
                {tr("queue_waiting_console")}
              </p>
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
          <ul className="@container flex flex-col gap-1.5 phone:gap-0" data-files-rows="">
            {entries.map((e) => {
              const full = join(path, e.name);
              const Icon = e.kind === "dir" ? Folder : e.kind === "link" ? Link2 : FileIcon;
              const opens = e.kind !== "file";
              const isPicked = selectedHere.has(e.name);
              // A phone's row ends with when it was changed: under the name beside the size, or
              // beside the name where there is no size to give (a folder never measured).
              const sized = e.kind === "file" || (e.kind === "dir" && !!folderSizes.of(e.name));
              const day = e.mtime ? formatDate(e.mtime * 1000, "date", lang) : "";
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
                    // A phone has one flat list, a line between the rows, as low as a finger allows.
                    "phone:min-h-12 phone:rounded-none phone:border-x-0 phone:border-t-0 phone:px-1 phone:py-1",
                    isPicked
                      ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]"
                      : "border-[var(--glass-edge)] bg-[var(--color-surface-raised)] hover:bg-[var(--color-float)] phone:bg-transparent",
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
                      "h-5 w-5 shrink-0 phone:h-7 phone:w-7 phone:stroke-[1.5]",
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
                    <span className={clsx("flex items-center gap-2 text-xs text-[var(--color-muted)] @md:hidden", !sized && "phone:hidden")}>
                      <span>{sizeText(e)}</span>
                      {day && <span className="ms-auto hidden phone:inline" data-testid="files-row-date">{day}</span>}
                    </span>
                  </div>
                  {day && !sized && (
                    <span className="hidden shrink-0 text-xs text-[var(--color-muted)] phone:inline @md:hidden" data-testid="files-row-date">
                      {day}
                    </span>
                  )}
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
                    {e.kind === "file" && isInstallPath(e.name) && (
                      <Button
                        variant="ghost"
                        className="px-2 @max-md:hidden"
                        onClick={() => void install([e.name])}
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
        {listing.state === "ok" && addHint && <p className="px-3 text-xs text-[var(--color-muted)] sm:px-4">{addHint}</p>}
      </section>

      {ask?.kind === "by_path" && (
        <Dialog title={tr("upload_by_path")} wide="form" onClose={() => setAsk(null)}>
          <UploadByPath
            onUpload={(p) => {
              setAsk(null);
              void upload([p]);
            }}
            onArchive={(p) => {
              setAsk(null);
              askArchive(p);
            }}
          />
        </Dialog>
      )}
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
      {ask?.kind === "rename_title" && (
        <RenameFromTitleDialog
          addr={addr}
          path={join(path, ask.entry.name)}
          name={ask.entry.name}
          onClose={() => setAsk(null)}
          onRename={async (name) => {
            const from = join(path, ask.entry.name);
            const to = join(path, name);
            await renamePath(addr, from, to);
            logAction(`rename: ${from} -> ${to}`);
            setAsk(null);
            void load(path);
          }}
        />
      )}
      {ask?.kind === "link" && (
        <LinkToFolderDialog
          addr={addr}
          dir={path}
          onClose={() => setAsk(null)}
          onStarted={(name) => {
            setAsk(null);
            setNotice({ tone: "good", text: tr("fs_link_started", { name }), toTransfers: true });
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
      {ask?.kind === "props" && <PropertiesDialog dir={path} entry={ask.entry} known={folderSizes.of(ask.entry.name)} lang={lang} addr={addr} onClose={() => setAsk(null)} />}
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
