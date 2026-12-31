import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router";
import clsx from "clsx";
import { ArrowDown, ArrowUp, CircleHelp, FilePlus, Files, FolderInput, Info, Layers, Link2, Loader2, OctagonX, Pause, Play, RotateCcw, Trash2, Upload, X } from "lucide-react";
import { EngineError, cancelInstall, getVolumes, listGames, moveQueueItem, pauseQueueItem, resumeQueueItem, type Volume } from "../api/engine";
import { BatchReview } from "../components/BatchReview";
import { BrowseEngine } from "../components/BrowseEngine";
import { Button, ErrorCard, RateFigures, Spinner } from "../components";
import { BrowserPickButtons, useBrowserPick, usePageDrop, type BrowserPicker } from "../components/BrowserPick";
import { InstallStageRail } from "../components/InstallStageRail";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { ArchiveDialog, startArchiveUpload, type ArchiveAsk } from "../components/ArchiveDialog";
import { useConfirm } from "../components/ConfirmDialog";
import { useUploadElsewhere } from "../components/UploadElsewhereDialog";
import { Dialog } from "../components/Dialog";
import { OnPs4Packages } from "../components/OnPs4Packages";
import { InstallHistory } from "../components/InstallHistory";
import { PackageDetailsDialog } from "../components/PackageDetailsDialog";
import { KeptCopy, leftCopy } from "../components/KeptCopy";
import { LinkLists } from "../components/LinkLists";
import { PlayInstalled } from "../components/PlayInstalled";
import { QueueControls } from "../components/QueueControls";
import { QueueWaits } from "../components/QueueWaits";
import { PreflightDialog } from "../components/PreflightDialog";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { ProgressBar } from "../components/ProgressBar";
import { isDesktopApp, pickFiles, pickFolder, pickPackages } from "../lib/desktop";
import { isArchivePath } from "../lib/archive";
import { driveOf } from "../lib/drives";
import { filesPathKey } from "../lib/filesViews";
import { isPhoneApp, releaseCopy } from "../lib/pickedFiles";
import { localBaseName, normalize } from "../lib/ps4Path";
import { safeGetItem } from "../lib/safeStorage";
import { readSavedFolders } from "../lib/savedFolders";
import { spacePlanLink } from "../lib/spacePlan";
import { moves } from "../lib/queueControls";
import { addRows, type BatchPlan, type BatchRow } from "../lib/uploadBatch";
import { consoleSettings, useConsoleSettingsStore } from "../state/consoleSettings";
import { useSettings } from "../state/settings";
import { uploadTo, type UploadSaid } from "../state/uploadTo";
import { UploadList } from "./Transfers";
import { formatBytes, formatSpeed, percent } from "../lib/format";
import { slowInstallKey } from "../lib/slowHint";
import { GAMES_LINK } from "../lib/gamesTab";
import { faqLink, installFixes, type InstallFix } from "../lib/installFix";
import { installStages } from "../lib/installStages";
import {
  canInstallOver,
  canRemove,
  installSummary,
  isPackageLink,
  packageKindKey,
  showsBar,
  type InstallItem,
  type InstallProblem,
  type InstallRowState,
} from "../lib/install";
import { isInstallPath } from "../lib/pkgParts";
import { errorText, plainText, withDetails } from "../lib/errorText";
import { logAction } from "../lib/appLog";
import { errorWords, useActivity } from "../state/activity";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { canBrowsePhone } from "../lib/androidStorage";
import { takeOpenedPackages, useOpenedPackages } from "../layout/OpenedWithApp";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

const STATE_KEY: Record<InstallRowState, string> = {
  waiting: "install_state_waiting",
  uninstalling: "install_state_uninstalling",
  starting: "install_state_starting",
  installing: "install_state_installing",
  done: "install_state_done",
  already: "install_state_already",
  failed: "install_state_failed",
};

type Tr = (key: string, params?: Record<string, string | number>) => string;

function problemText(tr: Tr, p: InstallProblem): string {
  const first = tr(p.key, p.params);
  const words = p.also ? `${first} ${tr(p.also)}` : first;
  return p.details ? `${words}\n${tr("err_details", { details: p.details })}` : words;
}

type Notice = UploadSaid;

/**
 * Upload & Install (/send): every way something gets onto the PS4, on one page. Drop or pick
 * anything: a package goes through its checks onto the install list, anything else is uploaded
 * into a folder on the PS4 (an archive can be extracted there). Then packages from a link, the
 * install list, the uploads, and what was installed before. The old /install and /upload land
 * here.
 */
export default function Send() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  // In a browser. Held here, not per PS4: sending to the engine can take hours, and goes on when
  // another PS4 is picked meanwhile.
  const page = useRef<HTMLDivElement>(null);
  const [arrived, setArrived] = useState<Arrived[]>([]);
  const picker = useBrowserPick({
    folder: true,
    keepWhole: "always",
    onStaged: (paths, part) => setArrived((prev) => [...prev, { paths, part }]),
  });
  const dropOver = usePageDrop(page, picker, !isDesktopApp() && !!ps4);
  return (
    <div ref={page} className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_install")} description={tr("install_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <SendView
            key={ps4.addr}
            addr={ps4.addr}
            name={ps4.name}
            picker={picker}
            dropOver={dropOver}
            arrived={arrived}
            onTaken={(taken) => setArrived((prev) => prev.filter((a) => !taken.includes(a)))}
          />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

/** What a browser sent to the engine, on its way to the list. */
interface Arrived {
  paths: string[];
  /** The rest did not get there. */
  part: boolean;
}

function SendView({
  addr,
  name,
  picker,
  dropOver,
  arrived,
  onTaken,
}: {
  addr: string;
  name?: string;
  picker: BrowserPicker;
  /** Files are being dragged over the page in a browser. */
  dropOver: boolean;
  arrived: Arrived[];
  onTaken: (taken: Arrived[]) => void;
}) {
  const tr = useTr();
  const desktop = isDesktopApp();
  const everyItem = useInstallQueue((s) => s.items);
  // This PS4's installs: another PS4's are on its own page (and on Tasks).
  const items = useMemo(() => everyItem.filter((i) => i.addr === addr), [everyItem, addr]);
  const queue = useInstallQueue((s) => s.queue);
  const add = useInstallQueue((s) => s.add);
  const addByCopy = useInstallQueue((s) => s.addByCopy);
  const remove = useInstallQueue((s) => s.remove);
  const reinstall = useInstallQueue((s) => s.reinstall);
  const installOver = useInstallQueue((s) => s.installOver);
  const refresh = useInstallQueue((s) => s.refresh);
  const listError = useInstallQueue((s) => s.error);
  const [windowOver, setDragOver] = useState(false);
  const dragOver = windowOver || dropOver;
  const [notice, setNotice] = useState<Notice | null>(null);
  const [confirm, setConfirm] = useState<InstallItem | null>(null);
  /** The package on this computer whose details are open. */
  const [details, setDetails] = useState<string | null>(null);
  /** Packages from this computer waiting for their checks before they go on the list. */
  const [pending, setPending] = useState<string[] | null>(null);
  /** Files and folders that are not packages, waiting for the folder they go into. */
  const [toUpload, setToUpload] = useState<string[]>([]);
  /** Archives to unpack, asked about one after another; the first is on screen. */
  const [archives, setArchives] = useState<ArchiveAsk[]>([]);
  const archive = archives.length > 0 ? archives[0] : null;
  /** Several sources: reviewed on the page before anything starts. */
  const [batch, setBatch] = useState<BatchRow[]>([]);
  const [batchDest, setBatchDest] = useState(() => firstDest(addr));
  const { confirm: askFirst, ask, dialog: confirmDialog } = useConfirm();
  const elsewhere = useUploadElsewhere();

  const batchRef = useRef(batch);
  useEffect(() => {
    batchRef.current = batch;
  }, [batch]);

  /** From this computer. Several at once (or more for the list that is open) are reviewed first;
   *  one package goes to the install checks, one of anything else is uploaded. `review`: on the
   *  list whatever it is. */
  const addLocal = useCallback((paths: string[], review = false) => {
    if (paths.length > 1 || (paths.length > 0 && (review || batchRef.current.length > 0))) {
      setNotice(null);
      setBatch((rows) => addRows(rows, paths));
      return;
    }
    const pkgs = paths.filter(isInstallPath);
    const others = paths.filter((p) => !isInstallPath(p));
    if (pkgs.length > 0) setPending((prev) => [...(prev ?? []), ...pkgs.filter((p) => !(prev ?? []).includes(p))]);
    if (others.length > 0) setToUpload((prev) => [...prev, ...others.filter((p) => !prev.includes(p))]);
    if (paths.length > 0) setNotice(null);
  }, []);

  // From a browser. Where not all of it arrived, the list says what did.
  useEffect(() => {
    if (arrived.length === 0) return;
    addLocal(
      arrived.flatMap((a) => a.paths),
      arrived.some((a) => a.part),
    );
    onTaken(arrived);
  }, [arrived, addLocal, onTaken]);

  const upload = async (dest: string) => {
    const sources = toUpload;
    setToUpload([]);
    keepDest(addr, dest);
    const said = await uploadTo({ addr, dest, sources, confirm: askFirst, ask, elsewhere: elsewhere.pick, tr });
    if (said) setNotice(said);
  };

  const startBatch = async (plan: BatchPlan) => {
    const dest = normalize(batchDest.trim());
    if (plan.upload.length + plan.unpack.length > 0) keepDest(addr, dest);
    // What was left out, and a copy a phone made of it, goes with the list.
    const used = new Set([...plan.install, ...plan.upload, ...plan.unpack]);
    for (const r of batch) if (!used.has(r.path)) releaseCopy(r.path);
    setBatch([]);
    setNotice(null);
    if (plan.install.length > 0) setPending((prev) => [...(prev ?? []), ...plan.install]);
    if (plan.unpack.length > 0) setArchives((prev) => [...prev, ...plan.unpack.map((src) => ({ src, dest }))]);
    if (plan.upload.length > 0) {
      const said = await uploadTo({ addr, dest, sources: plan.upload, confirm: askFirst, ask, elsewhere: elsewhere.pick, tr });
      if (said) setNotice(said);
    }
  };

  // A .pkg (or a package link) the app was opened with: into the checks, as if picked here.
  const opened = useOpenedPackages((s) => s.packages);
  useEffect(() => {
    if (opened.length === 0) return;
    const taken = takeOpenedPackages();
    if (taken.length > 0) setPending((prev) => [...(prev ?? []), ...taken.filter((p) => !(prev ?? []).includes(p))]);
  }, [opened]);

  // Files dropped on the window (desktop app).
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
            addLocal(p.paths);
          }
        }),
      )
      .then((fn) => {
        if (gone) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // No drag and drop then; the button still works.
      });
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [desktop, addLocal]);

  const pick = async (what: "packages" | "files" | "folder") => {
    try {
      addLocal(
        what === "packages"
          ? await pickPackages(tr("install_pick"), tr("install_pkg_filter"), { parts: true })
          : what === "files"
            ? await pickFiles(tr("upload_pick_files"))
            : await pickFolder(tr("upload_pick_folder")),
      );
    } catch (e) {
      setNotice({ tone: "bad", text: withDetails(tr, "dialog_failed", e) });
    }
  };

  /** Pause, Resume or Move on the engine's queue; what it refuses is said. */
  const change = async (job: Promise<unknown>) => {
    try {
      await job;
      setNotice((n) => (n?.tone === "bad" ? null : n));
    } catch (e) {
      setNotice({ tone: "bad", text: errorText(tr, e) });
    }
    await refresh();
  };

  const sum = installSummary(items);

  return (
    <div className="relative flex flex-col gap-4">
      {dragOver && (
        <div className="pointer-events-none fixed inset-0 z-30 flex items-center justify-center bg-black/40">
          <div className="surface-panel px-6 py-4 text-base font-semibold">{tr("install_drop_title")}</div>
        </div>
      )}

      <section
        aria-label={tr("install_add_title")}
        className={clsx(
          "rounded-[var(--radius-panel)] border-2 border-dashed p-6 text-center transition-colors",
          dragOver ? "border-[var(--color-accent)] bg-[var(--color-accent-soft)]" : "border-[var(--color-border-strong)]",
        )}
        data-testid="install-drop-zone"
      >
        <div className="flex flex-col items-center gap-4">
          <div className="flex items-center gap-3">
            <span className="grid h-11 w-11 shrink-0 place-items-center rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] text-[var(--color-accent-bright)] shadow-[var(--edge-highlight),var(--shadow-1)]">
              <Upload size={18} aria-hidden />
            </span>
            <h2 className="text-start text-base font-semibold sm:text-lg">{tr("install_drop_title")}</h2>
          </div>
          {desktop ? (
            <>
              <div className="flex flex-wrap justify-center gap-2">
                <Button variant="primary" size="lg" leftIcon={<FilePlus className="h-4 w-4" aria-hidden />} onClick={() => void pick("packages")}>
                  {tr("install_pick")}
                </Button>
                <Button size="lg" leftIcon={<Files className="h-4 w-4" aria-hidden />} onClick={() => void pick("files")}>
                  {tr("browser_pick_files")}
                </Button>
                {/* A phone's own file window picks files only. */}
                {(!isPhoneApp() || canBrowsePhone()) && (
                  <Button size="lg" leftIcon={<FolderInput className="h-4 w-4" aria-hidden />} onClick={() => void pick("folder")}>
                    {tr("browser_pick_folder")}
                  </Button>
                )}
              </div>
              {isPhoneApp() && !canBrowsePhone() && <p className="max-w-xl text-xs text-[var(--color-muted)]">{tr("picked_copy_hint")}</p>}
            </>
          ) : (
            <>
              <BrowserPickButtons picker={picker} folder hint={tr("browser_pick_hint_drop")} />
              <details className="w-full max-w-2xl text-start">
                <summary className="cursor-pointer text-xs text-[var(--color-muted)]">{tr("browser_pick_by_path")}</summary>
                <div className="mt-2">
                  <AddByPath onAdd={(p) => addLocal([p])} />
                </div>
              </details>
            </>
          )}
          <ul className="max-w-2xl list-disc space-y-1 ps-5 text-start text-xs text-[var(--color-muted)]">
            <li>{tr("install_keep_open")}</li>
            <li>{tr("install_queue_shared")}</li>
          </ul>
        </div>
      </section>

      <Card title={tr("install_link_title")} icon={Link2}>
        <AddByLink onAdd={(url) => setPending((prev) => [...(prev ?? []), url])} />
      </Card>
      <LinkLists addr={addr} />
      {batch.length > 0 && (
        <BatchReview
          addr={addr}
          rows={batch}
          folder={batchDest.trim().startsWith("/") ? normalize(batchDest.trim()) : null}
          destination={<DestField addr={addr} value={batchDest} onChange={setBatchDest} />}
          onRows={(rows) => {
            const left = new Set(rows.map((r) => r.path));
            for (const r of batch) if (!left.has(r.path)) releaseCopy(r.path);
            setBatch(rows);
          }}
          onStart={(plan) => void startBatch(plan)}
          onClear={() => {
            for (const r of batch) releaseCopy(r.path);
            setBatch([]);
          }}
        />
      )}

      <QueueControls addr={addr} />

      <QueueWaits addr={addr} name={name} />

      {listError && (
        <ErrorCard words={plainText(tr, listError)} onRetry={() => void refresh()} />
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
              <Link to="/tasks?view=now" className="font-medium underline underline-offset-2">
                {tr("open_transfers")}
              </Link>
            )}
          </span>
          <button type="button" onClick={() => setNotice(null)} aria-label={tr("dismiss")} title={tr("dismiss")}>
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
      )}

      {items.length === 0 ? (
        <Card title={tr("install_empty_title")}>
          <p className="text-sm text-[var(--color-muted)]">{tr("install_empty_body")}</p>
        </Card>
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="text-sm text-[var(--color-muted)]">
              {sum.busy + sum.waiting > 0
                ? tr("install_summary_active", { count: sum.busy + sum.waiting })
                : tr("install_summary_idle")}
            </p>
            {sum.done > 0 && (
              <Button variant="ghost" onClick={() => items.filter((i) => i.state === "done").forEach((i) => remove(i.id))}>
                {tr("install_clear_done")}
              </Button>
            )}
          </div>
          <ul className="flex flex-col gap-3">
            {items.map((item) => (
              <InstallRow
                key={item.id}
                item={item}
                onRemove={() => remove(item.id)}
                onReinstall={() => setConfirm(item)}
                onOver={() => installOver(item.id)}
                onByCopy={() => addByCopy(addr, [item.path], item.id)}
                onResume={() => void change(resumeQueueItem(item.id))}
                onPause={() => void change(pauseQueueItem(item.id))}
                onMove={(to) => void change(moveQueueItem(item.id, to))}
                move={moves(queue, item.id)}
                onDetails={item.source === "computer" ? () => setDetails(item.path) : undefined}
              />
            ))}
          </ul>
        </>
      )}

      <UploadList addr={addr} />

      <OnPs4Packages addr={addr} />

      <InstallHistory key={addr} addr={addr} />

      {confirmDialog}
      {elsewhere.dialog}
      {toUpload.length > 0 && (
        <UploadDialog
          addr={addr}
          sources={toUpload}
          onClose={() => {
            for (const src of toUpload) releaseCopy(src);
            setToUpload([]);
          }}
          onUpload={(dest) => void upload(dest)}
          onExtract={(src, dest) => {
            setToUpload([]);
            setArchives([{ src, dest }]);
          }}
        />
      )}
      {archive && !pending && (
        <ArchiveDialog
          key={archive.src}
          addr={addr}
          ask={archive}
          onClose={() => {
            releaseCopy(archive.src);
            setArchives((list) => list.slice(1));
          }}
          onStart={async (password, excludes) => {
            await startArchiveUpload(addr, archive, password, excludes);
            setArchives((list) => list.slice(1));
            setNotice({ tone: "good", text: tr("archive_added", { name: localBaseName(archive.src) }), toTransfers: true });
          }}
        />
      )}

      {details && <PackageDetailsDialog path={details} addr={addr} onClose={() => setDetails(null)} />}

      {pending && (
        <PreflightDialog
          key={pending.join("\n")}
          addr={addr}
          paths={pending}
          onAdd={(paths, over) => add(addr, "computer", paths, over)}
          onClose={() => setPending(null)}
        />
      )}

      {confirm && (
        <ReinstallDialog
          item={confirm}
          onCancel={() => setConfirm(null)}
          onConfirm={() => {
            reinstall(confirm.id);
            setConfirm(null);
          }}
        />
      )}
    </div>
  );
}

/** Where an upload goes to start with: the start folder from Settings, else where the last one from
 *  here went on this PS4, else the folder Files was left in. */
function firstDest(addr: string): string {
  const last = consoleSettings(addr).sendFolder || (safeGetItem(filesPathKey(addr)) ?? "");
  return useSettings.getState().startFolder || (last !== "/" ? last : "") || "/data";
}

function keepDest(addr: string, dest: string): void {
  if (dest.startsWith("/") && dest !== consoleSettings(addr).sendFolder) useConsoleSettingsStore.getState().set(addr, { sendFolder: dest });
}

/** The folder on the PS4 uploads go into, with the saved ones a press away and the room on its
 *  drive. */
function DestField({ addr, value, onChange }: { addr: string; value: string; onChange: (v: string) => void }) {
  const tr = useTr();
  const saved = readSavedFolders();
  const [volumes, setVolumes] = useState<Volume[]>([]);
  useEffect(() => {
    let gone = false;
    getVolumes(addr, { quiet: true }).then(
      (v) => !gone && setVolumes(v),
      // Not known: nothing is said about room, and the upload checks it.
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  const drive = driveOf(volumes, normalize(value.trim()));
  return (
    <div className="flex flex-col gap-3 text-sm">
      <label className="flex flex-col gap-1">
        <span className="text-[var(--color-muted)]">{tr("sources_send_dest")}</span>
        <input
          className={`${fieldClass} font-mono`}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          dir="ltr"
          data-testid="send-dest"
        />
        {drive && (
          <span className="text-xs text-[var(--color-muted)]" data-testid="send-dest-room">
            {tr("free_space", { free: formatBytes(drive.free), total: formatBytes(drive.total) })}
          </span>
        )}
      </label>
      {saved.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {saved.map((f) => (
            <button key={f} type="button" className="chip min-h-8 max-w-full px-3 text-xs" aria-pressed={f === normalize(value.trim())} onClick={() => onChange(f)}>
              <span className="truncate" dir="ltr">
                {f}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Where what is not a package goes: the folder on the PS4 it is uploaded into. */
function UploadDialog({
  addr,
  sources,
  onClose,
  onUpload,
  onExtract,
}: {
  addr: string;
  sources: string[];
  onClose: () => void;
  onUpload: (dest: string) => void;
  /** One archive: extract it into the folder instead. */
  onExtract: (src: string, dest: string) => void;
}) {
  const tr = useTr();
  const [dest, setDest] = useState(() => firstDest(addr));
  const ok = dest.trim().startsWith("/");
  const folder = normalize(dest.trim());
  const archive = sources.length === 1 && isArchivePath(sources[0]) ? sources[0] : null;
  return (
    <Dialog title={tr("activity_kind_upload")} onClose={onClose}>
      <form
        className="flex flex-col gap-3 text-sm"
        onSubmit={(e) => {
          e.preventDefault();
          if (ok) onUpload(folder);
        }}
      >
        <ul className="flex max-h-40 flex-col gap-0.5 overflow-y-auto">
          {sources.map((s) => (
            <li key={s} className="truncate" dir="auto" title={s}>
              {localBaseName(s)}
            </li>
          ))}
        </ul>
        <DestField addr={addr} value={dest} onChange={setDest} />
        <div className="flex flex-wrap justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          {archive && (
            <Button disabled={!ok} onClick={() => onExtract(archive, folder)}>
              {tr("archive_extract_here")}
            </Button>
          )}
          <Button type="submit" variant="primary" disabled={!ok}>
            {tr("upload_here")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function InstallRow({
  item,
  onRemove,
  onReinstall,
  onOver,
  onByCopy,
  onResume,
  onPause,
  onMove,
  move,
  onDetails,
}: {
  item: InstallItem;
  onRemove: () => void;
  onReinstall: () => void;
  onOver: () => void;
  /** Copied to the PS4 first, and installed from there. */
  onByCopy: () => void;
  /** Back in line, for an item paused on the engine's queue. */
  onResume: () => void;
  /** Waits until it is resumed, and lets the next one go. */
  onPause: () => void;
  onMove: (position: number) => void;
  /** The places one up and one down its PS4's line, for an item that waits. */
  move: { up: number | null; down: number | null };
  /** The package is on this computer: its details can be read. */
  onDetails?: () => void;
}) {
  const tr = useTr();
  const [askCancel, setAskCancel] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [cancelError, setCancelError] = useState<string | null>(null);
  const [cancelNote, setCancelNote] = useState<string | null>(null);
  const kindKey = packageKindKey(item.type, item.patch);
  const canCancel = item.state === "installing" && !!item.task && !cancelNote;

  const stopInstall = async () => {
    if (!item.task) return;
    setCancelling(true);
    setCancelError(null);
    logAction(`install: cancel task ${item.task} (${item.name})`);
    const { start, finish } = useActivity.getState();
    const act = start("install_cancel", item.name, { addr: item.addr, detail: item.contentId || item.titleId });
    try {
      const r = await cancelInstall(item.addr, item.task);
      finish(act, "done");
      // The engine's queue sees the install end at its next look; say so here meanwhile.
      setCancelNote(tr(r.unregistered ? "install_cancelled" : "install_cancel_still_listed"));
      setAskCancel(false);
      void useInstallQueue.getState().refresh();
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setCancelError(
        e instanceof EngineError && e.reason === "not_found" ? tr("install_cancel_unknown") : errorText(tr, e),
      );
    } finally {
      setCancelling(false);
    }
  };
  const pct = percent(item.transferred, item.length);
  const slow = item.state === "installing" && !item.paused ? slowInstallKey(item.lately) : null;
  const tone =
    item.state === "done"
      ? "good"
      : item.state === "failed"
        ? "bad"
        : item.state === "waiting" || item.state === "already"
          ? "idle"
          : "warn";
  const ids = [item.contentId || item.titleId].filter(Boolean);
  const facts = [kindKey ? tr(kindKey) : "", item.size > 0 ? formatBytes(item.size) : ""].filter(Boolean);

  return (
    <li className="surface-panel flex flex-col gap-2 p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-[1_1_12rem]">
          <p className="truncate text-sm font-medium" dir="auto" title={item.path}>
            {item.name}
          </p>
          {ids.length > 0 && (
            <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
              {ids[0]}
            </p>
          )}
          <p className="text-xs text-[var(--color-muted)]">
            {[...facts, item.source === "console" ? tr("install_from_ps4") : ""].filter(Boolean).join(" · ")}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-1">
          {onDetails && (
            <Button
              variant="ghost"
              onClick={onDetails}
              aria-label={tr("pkg_details_name", { name: item.name })}
              title={tr("pkg_details_name", { name: item.name })}
            >
              <Info className="h-4 w-4" aria-hidden />
              {tr("pkg_details")}
            </Button>
          )}
          {move.up !== null && (
            <Button
              variant="ghost"
              onClick={() => onMove(move.up as number)}
              aria-label={tr("queue_move_up_name", { name: item.name })}
              title={tr("queue_move_up")}
            >
              <ArrowUp className="h-4 w-4" aria-hidden />
            </Button>
          )}
          {move.down !== null && (
            <Button
              variant="ghost"
              onClick={() => onMove(move.down as number)}
              aria-label={`${tr("queue_move_down")}: ${item.name}`}
              title={tr("queue_move_down")}
            >
              <ArrowDown className="h-4 w-4" aria-hidden />
            </Button>
          )}
          {item.state === "waiting" && !item.paused && (
            <Button variant="ghost" onClick={onPause}>
              <Pause className="h-4 w-4" aria-hidden />
              {tr("transfer_pause")}
            </Button>
          )}
          {item.paused && (
            <Button variant="ghost" onClick={onResume}>
              <Play className="h-4 w-4" aria-hidden />
              {tr(item.waitsForGame ? "install_anyway" : "transfer_resume")}
            </Button>
          )}
          {item.state === "already" && canInstallOver(item) && (
            <Button variant="ghost" className="max-sm:order-last max-sm:basis-full max-sm:justify-start" onClick={onOver}>
              <Layers className="h-4 w-4 shrink-0" aria-hidden />
              {tr("install_over")}
            </Button>
          )}
          {item.state === "already" && item.titleId && (
            // On a phone its long label gets a line of its own under the name, not three squeezed ones.
            <Button variant="ghost" className="max-sm:order-last max-sm:basis-full max-sm:justify-start" onClick={onReinstall}>
              <RotateCcw className="h-4 w-4 shrink-0" aria-hidden />
              {tr("install_reinstall")}
            </Button>
          )}
          {canCancel && (
            <Button variant="danger" onClick={() => setAskCancel(true)} aria-label={tr("install_cancel_name", { name: item.name })}>
              <OctagonX className="h-4 w-4" aria-hidden />
              {tr("install_cancel")}
            </Button>
          )}
          {canRemove(item) && (
            <Button variant="ghost" onClick={onRemove} aria-label={tr("install_remove_name", { name: item.name })}>
              <Trash2 className="h-4 w-4" aria-hidden />
              {tr("remove")}
            </Button>
          )}
        </div>
      </div>

      {showsBar(item) && (
        <ProgressBar
          label={item.name}
          value={item.state === "done" ? 100 : item.length > 0 ? pct : null}
          tone={item.state === "done" ? "good" : item.state === "failed" ? "bad" : "accent"}
        />
      )}

      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-[var(--color-muted)]">
        <StatusDot
          tone={tone}
          label={tr(
            item.waitsForGame
              ? "install_state_waits_game"
              : item.paused
              ? "install_state_paused"
              : item.state === "installing" && item.preparing
                ? "install_state_preparing"
                : STATE_KEY[item.state],
          )}
        />
        {item.state === "installing" && item.length > 0 && (
          <span dir="ltr">
            {formatBytes(item.transferred)} / {formatBytes(item.length)} ({pct}%)
          </span>
        )}
        {item.state === "installing" && item.length > 0 && !item.paused && (
          <RateFigures id={item.id} done={item.transferred} total={item.length} />
        )}
        {(item.state === "uninstalling" || item.state === "starting") && <Spinner size={12} />}
      </div>
      {slow && item.lately && (
        <p className="text-xs text-[var(--color-muted)]" data-testid="install-slow">
          {tr(slow, { speed: formatSpeed(item.lately.bytesPerSec) })}
        </p>
      )}
      <InstallStageRail stages={installStages(item)} pct={item.length > 0 ? pct : null} />

      {item.state === "already" && (
        <p className="text-sm text-[var(--color-muted)]">
          {tr(item.over ? "install_over_refused" : item.titleId ? "install_already_hint" : "install_already_hint_games")}
          {canInstallOver(item) && ` ${tr("install_over_hint")}`}
        </p>
      )}
      {item.problem && (
        <p
          role={item.state === "failed" ? "alert" : undefined}
          className={clsx("text-sm", item.state === "failed" ? "text-[var(--color-bad)]" : "text-[var(--color-warn)]")}
        >
          {problemText(tr, item.problem)}
        </p>
      )}
      <InstallFixActions item={item} onRetry={onResume} onByCopy={onByCopy} />
      {item.state === "done" &&
        (item.titleId ? (
          <PlayInstalled addr={item.addr} titleId={item.titleId} name={item.name} />
        ) : (
          <Link
            to="/games"
            className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
          >
            {tr("install_open_games")}
          </Link>
        ))}
      {leftCopy(item) && <KeptCopy item={item} />}
      {cancelNote && <p className="text-sm text-[var(--color-warn)]">{cancelNote}</p>}
      {askCancel && (
        <Dialog title={tr("install_cancel_title", { name: item.name })} onClose={() => setAskCancel(false)}>
          <p className="text-sm">{tr("install_cancel_confirm")}</p>
          {cancelError && (
            <p role="alert" className="error-text mt-2 text-sm text-[var(--color-bad)]">
              {cancelError}
            </p>
          )}
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setAskCancel(false)}>{tr("cancel")}</Button>
            <Button variant="danger" disabled={cancelling} onClick={() => void stopInstall()}>
              {cancelling && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
              {tr("install_cancel")}
            </Button>
          </div>
        </Dialog>
      )}
    </li>
  );
}

const FIX_LINK: Record<Exclude<InstallFix, "retry" | "by_copy">, { to: string; key: string }> = {
  free_space: { to: "/cleanup", key: "install_fix_free_space" },
  find_game: { to: GAMES_LINK, key: "install_fix_find_game" },
  check_games: { to: "/games", key: "install_fix_check_games" },
  check_network: { to: "/connection?tab=health", key: "install_fix_check_network" },
};

/** Under a failed install: what can help (try again, free up space, find the game, check the
 *  network) and the FAQ's answer for it. */
function InstallFixActions({ item, onRetry, onByCopy }: { item: InstallItem; onRetry: () => void; onByCopy: () => void }) {
  const tr = useTr();
  const navigate = useNavigate();
  const { fixes: all, faq } = installFixes(item);
  // (A phone's own copy of the package goes as soon as its install is off the list.)
  const fixes = all.filter((f) => f !== "by_copy" || !isPhoneApp());
  if (!fixes.length && !faq) return null;
  return (
    <div className="flex flex-wrap items-center gap-1.5" data-testid="install-fixes">
      {fixes.map((f) =>
        f === "retry" ? (
          <Button
            key={f}
            size="sm"
            variant="secondary"
            onClick={onRetry}
            leftIcon={<RotateCcw className="h-3.5 w-3.5" aria-hidden />}
            aria-label={tr("install_retry_name", { name: item.name })}
          >
            {tr("install_retry")}
          </Button>
        ) : f === "by_copy" ? (
          <Button key={f} size="sm" variant="primary" onClick={onByCopy} title={tr("install_by_copy_hint")}>
            {tr("install_by_copy")}
          </Button>
        ) : (
          <Button key={f} size="sm" variant="secondary" onClick={() => void navigate(f === "free_space" ? spacePlanLink(item.size || item.length) : FIX_LINK[f].to)}>
            {tr(FIX_LINK[f].key)}
          </Button>
        ),
      )}
      {faq && (
        <Link
          to={faqLink(faq)}
          className="inline-flex items-center gap-1 text-xs font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <CircleHelp className="h-3.5 w-3.5" aria-hidden />
          {tr("install_fix_faq")}
        </Link>
      )}
    </div>
  );
}

/** "Uninstall and install again": names the game (from the PS4's games list when it's there). */
function ReinstallDialog({
  item,
  onCancel,
  onConfirm,
}: {
  item: InstallItem;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const tr = useTr();
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    let gone = false;
    listGames(item.addr)
      .then((games) => {
        const g = games.find((x) => x.titleId === item.titleId);
        if (!gone && g) setName(g.name);
      })
      .catch(() => {
        // The title ID names it then.
      });
    return () => {
      gone = true;
    };
  }, [item.addr, item.titleId]);
  const label = name ? `${name} (${item.titleId})` : item.titleId;
  return (
    <Dialog title={tr("install_reinstall")} onClose={onCancel}>
      <div className="flex flex-col gap-3">
        <p className="text-sm">{tr("install_reinstall_confirm", { name: label })}</p>
        <p className="text-sm text-[var(--color-muted)]">{tr("install_reinstall_note")}</p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button onClick={onCancel}>{tr("cancel")}</Button>
          <Button variant="danger" onClick={onConfirm}>
            {tr("install_reinstall_yes")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/** In a browser there is no file window: type the path of a file or folder on the computer running
 *  the app. */
function AddByPath({ onAdd }: { onAdd: (path: string) => void }) {
  const tr = useTr();
  const [value, setValue] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const v = value.trim();
    if (!v) return;
    onAdd(v);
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
      <BrowseEngine kind="any" onPick={onAdd} />
      <Button type="submit" disabled={!value.trim()}>
        {tr("install_add")}
      </Button>
    </form>
  );
}

/** Install from a link: an http(s) address of a .pkg. The PS4 downloads it from there itself;
 *  the checks before the install read only its size and header. */
function AddByLink({ onAdd }: { onAdd: (url: string) => void }) {
  const tr = useTr();
  const [value, setValue] = useState("");
  const [bad, setBad] = useState(false);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const v = value.trim();
    if (!isPackageLink(v)) {
      setBad(true);
      return;
    }
    setBad(false);
    onAdd(v);
    setValue("");
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-2">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("install_link_label")}</span>
          <input
            className={fieldClass}
            value={value}
            onChange={(e) => {
              setValue(e.target.value);
              setBad(false);
            }}
            placeholder="https://example.com/game.pkg"
            autoComplete="off"
            spellCheck={false}
            inputMode="url"
            aria-invalid={bad}
            aria-describedby={bad ? "install-link-error" : undefined}
            dir="ltr"
          />
        </label>
        <Button type="submit" disabled={!value.trim()}>
          {tr("install_add")}
        </Button>
      </div>
      {bad && (
        <p id="install-link-error" role="alert" className="text-sm text-[var(--color-bad)]">
          {tr("install_link_bad")}
        </p>
      )}
      <p className="text-xs text-[var(--color-muted)]">{tr("install_link_hint")}</p>
    </form>
  );
}
