import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useSearchParams } from "react-router";
import clsx from "clsx";
import { ChevronLeft, ChevronRight, Download, Film, Image as ImageIcon, ImageOff, Images, Loader2, RefreshCw, Share2, Square, SquareCheck, Trash2, Usb, Video } from "lucide-react";
import { Tabs } from "../components/Tabs";
import {
  captureFileUrl,
  captureThumbUrl,
  deleteCaptures,
  listCaptures,
  type Capture,
  type CaptureKind,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { EmptyState, ErrorCard, OpenConnectionLink, RateFigures } from "../components";
import { Dialog } from "../components/Dialog";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { ProgressBar } from "../components/ProgressBar";
import { logAction } from "../lib/appLog";
import {
  CAPTURE_SORTS,
  captureGames,
  capturesOfGame,
  downloadNames,
  filterCaptures,
  joinLocal,
  sortCaptures,
  stepIndex,
  type CaptureSort,
} from "../lib/captures";
import { canShareCaptures, shareCapture } from "../lib/captureShare";
import { downloadBlob, downloadToPath, isDesktopApp, pickSaveFolder, pickSavePath, canShowInFolder, showInFolder } from "../lib/desktop";
import { errorText, failedWith, needsConnection, withDetails } from "../lib/errorText";
import { formatBytes, percent } from "../lib/format";
import { isPhoneApp } from "../lib/pickedFiles";
import { saveCapture } from "../lib/rpCapture";
import { errorWords, setStopper, useActivity } from "../state/activity";
import { useLangStore, useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { formatDate } from "../lib/formatDate";
import { SharePanel } from "./Share/SharePanel";

const selectClass =
  "min-h-9 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm";

type ListState =
  | { state: "loading" }
  | { state: "error"; error: unknown; connection: boolean }
  | { state: "ok"; items: Capture[]; truncated: boolean };

/** Between two downloads given to the browser. */
const BROWSER_GAP_MS = 700;

/** A download or a delete of the selected captures. */
interface Work {
  kind: "download" | "delete";
  /** The browser downloads them: how it goes is in its own list, only what it was given is known. */
  browser?: boolean;
  done: number;
  total: number;
  /** Bytes of the file being downloaded, and of all of them. */
  bytes: number;
  totalBytes: number;
  finished: boolean;
  /** Where the downloads went (a folder, or the one file). */
  dest?: string;
  error?: string;
  /** Where a phone's app put the last one ("Photos", an album, a file). */
  saved?: string;
}

export default function Captures() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_captures")} description={tr("captures_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <Gallery key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function Gallery({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const desktop = isDesktopApp();
  const [list, setList] = useState<ListState>({ state: "loading" });
  const [params, setParams] = useSearchParams();
  const kind: CaptureKind = params.get("tab") === "videos" ? "video" : "photo";
  const showKind = useCallback(
    (k: CaptureKind) =>
      setParams(
        (p) => {
          const q = new URLSearchParams(p);
          q.delete("game");
          if (k === "video") q.set("tab", "videos");
          else q.delete("tab");
          return q;
        },
        { replace: true },
      ),
    [setParams],
  );
  const [game, setGame] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [work, setWork] = useState<Work | null>(null);
  const [askDelete, setAskDelete] = useState<Capture[] | null>(null);
  /** The captures being shared with a friend. */
  const [sharing, setSharing] = useState<Capture[] | null>(null);
  const [sort, setSort] = useState<CaptureSort>("newest");
  /** The capture open in the viewer (its path). */
  const [viewing, setViewing] = useState<string | null>(null);

  const load = useCallback(async () => {
    setList({ state: "loading" });
    try {
      const r = await listCaptures(addr);
      setList({ state: "ok", items: r.items, truncated: r.truncated });
      // Read again each time the screen is shown: what is still there stays ticked.
      setSelected((s) => new Set(r.items.map((i) => i.path).filter((p) => s.has(p))));
    } catch (e) {
      setList({ state: "error", error: e, connection: needsConnection(e) });
    }
  }, [addr]);

  useEffect(() => {
    void load();
  }, [load]);

  const items = useMemo(() => (list.state === "ok" ? list.items : []), [list]);
  // A game's page links here with its name: its captures only, when there are any. Used up, so
  // the filter can be changed after.
  const asked = params.get("game");
  useEffect(() => {
    if (asked === null || list.state !== "ok") return;
    const found = capturesOfGame(list.items, asked);
    if (found) {
      setGame(found.game);
      setSelected(new Set());
    }
    // The address is used up, whether or not there were any.
    showKind(found ? found.kind : kind);
  }, [asked, list, kind, showKind]);
  const games = useMemo(() => captureGames(items, kind), [items, kind]);
  const shown = useMemo(() => sortCaptures(filterCaptures(items, kind, game), sort), [items, kind, game, sort]);
  const picked = shown.filter((c) => selected.has(c.path));
  const pickedDeletable = picked.filter((c) => c.deletable);
  const running = !!work && !work.finished;

  // The tab is in the address (`?tab=videos`): a link can open one, and Back goes back to it.
  const switchKind = (k: CaptureKind) => {
    setGame(null);
    setSelected(new Set());
    showKind(k);
  };
  const toggle = (path: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  const allPicked = shown.length > 0 && picked.length === shown.length;

  const dateFmt = (mtime: number) => {
    if (!mtime) return "";
    return formatDate(mtime * 1000, "datetime", lang);
  };

  // ------------------------------------------------------------ download

  /** In a browser: the browser downloads each one itself, onto the device it runs on. One after
   *  another: of many started in the same moment it drops some without a word. */
  const browserDownload = async (caps: Capture[]) => {
    logAction(`captures download: ${caps.length} in the browser`);
    setWork({ kind: "download", browser: true, done: 0, total: caps.length, bytes: 0, totalBytes: 0, finished: false });
    for (const [i, c] of caps.entries()) {
      if (i > 0) await new Promise((r) => setTimeout(r, BROWSER_GAP_MS));
      const a = document.createElement("a");
      a.href = captureFileUrl(addr, c.path, true);
      a.download = c.name;
      a.rel = "noopener";
      document.body.appendChild(a);
      a.click();
      a.remove();
      setWork((w) => (w ? { ...w, done: i + 1 } : w));
    }
    setWork((w) => (w ? { ...w, finished: true } : w));
  };

  /** In a phone's app several go one after another into Photos (or, where that is refused, the
   *  app's folder): its page may not write into a folder. One that fails does not stop the rest. */
  const phoneDownload = async (caps: Capture[]) => {
    const totalBytes = caps.reduce((n, c) => n + c.size, 0);
    logAction(`captures download: ${caps.length} on a phone`);
    const { start, update, finish } = useActivity.getState();
    const act = start("download", tr("captures_count", { n: caps.length }), { addr, totalBytes });
    const abort = new AbortController();
    setStopper(act, () => abort.abort());
    setWork({ kind: "download", done: 0, total: caps.length, bytes: 0, totalBytes, finished: false });
    let [saved, bytes, failed] = [0, 0, 0];
    let where: string | undefined;
    let failure: string | undefined;
    for (const c of caps) {
      try {
        const blob = await downloadBlob(captureFileUrl(addr, c.path, true), abort.signal);
        where = (await saveCapture(blob, c.name, true)).where ?? where;
        saved++;
        bytes += blob.size;
      } catch (e) {
        if (abort.signal.aborted) break;
        failed++;
        failure ??= errorText(tr, e);
        // The engine or the PS4 is not answering: no point asking for the rest.
        if (needsConnection(e)) {
          failed = caps.length - saved;
          break;
        }
      }
      update(act, { bytes, totalBytes });
      setWork((w) => (w ? { ...w, done: saved, bytes, saved: where } : w));
    }
    const stopped = abort.signal.aborted;
    const error = stopped
      ? tr("captures_download_stopped")
      : failed
        ? `${tr("captures_download_failed_some", { n: failed, total: caps.length })}\n${failure}`
        : undefined;
    finish(act, stopped ? "stopped" : failed ? "failed" : "done", { bytes, ...(failed && !stopped ? { error } : {}) });
    setWork((w) => (w ? { ...w, finished: true, error } : w));
  };

  const download = async (caps: Capture[]) => {
    if (!caps.length) return;
    if (!desktop) {
      await browserDownload(caps);
      return;
    }
    if (caps.length > 1 && isPhoneApp()) return phoneDownload(caps);
    // One file: where to save it; several: the folder they go to.
    let targets: { cap: Capture; dest: string }[];
    let destShown: string;
    try {
      if (caps.length === 1) {
        const dest = await pickSavePath(caps[0].name, tr("download_save_as"));
        if (!dest) return;
        targets = [{ cap: caps[0], dest }];
        destShown = dest;
      } else {
        const dir = await pickSaveFolder(tr("captures_pick_folder"));
        if (!dir) return;
        const names = downloadNames(caps);
        targets = caps.map((cap) => ({ cap, dest: joinLocal(dir, names.get(cap.path) ?? cap.name) }));
        destShown = dir;
      }
    } catch (e) {
      setWork({ kind: "download", done: 0, total: 0, bytes: 0, totalBytes: 0, finished: true, error: withDetails(tr, "dialog_failed", e) });
      return;
    }
    const totalBytes = caps.reduce((n, c) => n + c.size, 0);
    const label = caps.length === 1 ? caps[0].name : tr("captures_count", { n: caps.length });
    logAction(`captures download: ${caps.length} to ${destShown}`);
    const { start, update, finish } = useActivity.getState();
    const act = start("download", label, { addr, detail: destShown, totalBytes });
    const abort = new AbortController();
    setStopper(act, () => abort.abort());
    setWork({ kind: "download", done: 0, total: caps.length, bytes: 0, totalBytes, finished: false, dest: destShown });
    let before = 0;
    let shownAt = 0;
    try {
      for (const [i, t] of targets.entries()) {
        const got = await downloadToPath(
          captureFileUrl(addr, t.cap.path, true),
          t.dest,
          (done) => {
            setWork((w) => (w ? { ...w, bytes: before + done } : w));
            const now = Date.now();
            if (now - shownAt >= 1000) {
              shownAt = now;
              update(act, { bytes: before + done, totalBytes });
            }
          },
          abort.signal,
        );
        before += got;
        setWork((w) => (w ? { ...w, done: i + 1, bytes: before } : w));
      }
      finish(act, "done", { bytes: before, totalBytes: before });
      setWork((w) => (w ? { ...w, finished: true } : w));
    } catch (e) {
      const stopped = abort.signal.aborted;
      finish(act, stopped ? "stopped" : "failed", stopped ? { bytes: before } : { error: errorWords(e), bytes: before });
      setWork((w) => (w ? { ...w, finished: true, error: stopped ? tr("captures_download_stopped") : errorText(tr, e) } : w));
    }
  };

  // ------------------------------------------------------------ delete

  // Each one goes with what the PS4 keeps beside it (engine captures.rs), one after another; one
  // that fails does not stop the rest, and stays selected.
  const removeAll = async (caps: Capture[]) => {
    setAskDelete(null);
    const label = caps.length === 1 ? caps[0].name : tr("captures_count", { n: caps.length });
    logAction(`captures delete: ${caps.length}`);
    const { start, finish } = useActivity.getState();
    const act = start("delete", label, { addr, detail: caps[0]?.path.slice(0, caps[0].path.lastIndexOf("/")) });
    setWork({ kind: "delete", done: 0, total: caps.length, bytes: 0, totalBytes: 0, finished: false });
    let gone = 0;
    let failure: string | undefined;
    const failed = new Set<string>();
    for (const c of caps) {
      try {
        const [r] = await deleteCaptures(addr, [c.path]);
        if (!r?.ok) {
          failed.add(c.path);
          failure ??= failedWith(tr, "captures_delete_failed_name", r?.error, { name: c.name });
          continue;
        }
        if (r.extraFailed.length) logAction(`captures delete: ${c.path}: ${r.extraFailed.length} file(s) beside it stayed`);
        gone++;
        setWork((w) => (w ? { ...w, done: gone } : w));
      } catch (e) {
        failed.add(c.path);
        failure ??= `${tr("captures_delete_failed_name", { name: c.name })}\n${errorText(tr, e)}`;
        // The engine or the PS4 is not answering: no point asking for the rest.
        if (needsConnection(e)) {
          for (const rest of caps.slice(caps.indexOf(c) + 1)) failed.add(rest.path);
          break;
        }
      }
    }
    if (failure && failed.size > 1) failure = `${tr("captures_delete_failed_some", { n: failed.size })}\n${failure}`;
    finish(act, failure ? "failed" : "done", failure ? { error: failure } : {});
    setWork((w) => (w ? { ...w, finished: true, error: failure } : w));
    setSelected(failed);
    void load();
  };

  // ------------------------------------------------------------ rendering

  const deleteShown = shown.some((c) => c.deletable);

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-3">
          <Tabs
            ariaLabel={tr("captures_list")}
            value={kind === "video" ? "videos" : "screenshots"}
            onChange={(id) => switchKind(id === "videos" ? "video" : "photo")}
            tabs={[
              { id: "screenshots", label: tr("captures_screenshots"), icon: ImageIcon },
              { id: "videos", label: tr("captures_videos"), icon: Video },
            ]}
          />
          <div className="flex flex-wrap items-center gap-2">
            {/* A long game name narrows the list, not the word before it. */}
            <label className="flex min-w-0 max-w-full items-center gap-2 text-sm">
              <span className="shrink-0 text-[var(--color-muted)]">{tr("captures_game")}</span>
              <select
                className={`${selectClass} min-w-0`}
                value={game ?? "\u0000all"}
                onChange={(e) => {
                  setGame(e.target.value === "\u0000all" ? null : e.target.value);
                  setSelected(new Set());
                }}
              >
                <option value={"\u0000all"}>{tr("captures_all_games")}</option>
                {games.map((g) => (
                  <option key={g.game} value={g.game}>
                    {(g.game || tr("captures_no_game")) + ` (${g.count})`}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex items-center gap-2 text-sm">
              <span className="shrink-0 text-[var(--color-muted)]">{tr("captures_sort")}</span>
              <select className={selectClass} value={sort} onChange={(e) => setSort(e.target.value as CaptureSort)}>
                {CAPTURE_SORTS.map((k) => (
                  <option key={k} value={k}>
                    {tr(`captures_sort_${k}`)}
                  </option>
                ))}
              </select>
            </label>
            <button type="button" className="chip ms-auto min-h-9 gap-2 px-4 text-sm" onClick={() => void load()} disabled={list.state === "loading"} title={tr("refresh")}>
              <RefreshCw size={15} aria-hidden />
              <span className="max-sm:sr-only">{tr("refresh")}</span>
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="ghost"
              disabled={!shown.length}
              onClick={() => setSelected(allPicked ? new Set() : new Set(shown.map((c) => c.path)))}
            >
              {allPicked ? <SquareCheck className="h-4 w-4" aria-hidden /> : <Square className="h-4 w-4" aria-hidden />}
              {tr(allPicked ? "captures_select_none" : "captures_select_all")}
            </Button>
            <Button variant="primary" disabled={!picked.length || running} onClick={() => void download(picked)}>
              <Download className="h-4 w-4" aria-hidden />
              {tr("captures_download_selected", { n: picked.length })}
            </Button>
            <Button disabled={!picked.length} onClick={() => setSharing(picked)} data-testid="captures-share">
              <Share2 className="h-4 w-4" aria-hidden />
              {tr("share_with_friend")}
            </Button>
            {deleteShown && (
              <Button variant="danger" disabled={!pickedDeletable.length || running} onClick={() => setAskDelete(pickedDeletable)}>
                <Trash2 className="h-4 w-4" aria-hidden />
                {tr("captures_delete_selected", { n: pickedDeletable.length })}
              </Button>
            )}
          </div>
      </div>

      {work && (
        <Card>
          <div className="flex flex-col gap-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-sm font-medium">
                {work.kind === "download"
                  ? work.finished && !work.error
                    ? tr(work.browser ? "captures_in_browser" : "captures_downloaded", { n: work.done })
                    : tr("captures_downloading", { done: work.done, total: work.total })
                  : work.finished && !work.error
                    ? tr("captures_deleted", { n: work.done })
                    : tr("captures_deleting", { done: work.done, total: work.total })}
                {work.kind === "download" && work.totalBytes > 0 && ` · ${formatBytes(work.bytes)} / ${formatBytes(work.totalBytes)}`}
                {work.kind === "download" && !work.browser && !work.finished && (
                  <RateFigures
                    id={`captures-${work.dest ?? ""}`}
                    done={work.bytes}
                    total={work.totalBytes}
                    prefix=" · "
                    className="font-normal text-[var(--color-muted)]"
                  />
                )}
              </p>
              {work.finished && (
                <div className="flex gap-2">
                  {work.kind === "download" && work.dest && !work.error && canShowInFolder() && (
                    <Button variant="ghost" onClick={() => void showInFolder(work.dest ?? "").catch(() => undefined)}>
                      {tr("show_in_folder")}
                    </Button>
                  )}
                  <Button variant="ghost" onClick={() => setWork(null)}>
                    {tr("dismiss")}
                  </Button>
                </div>
              )}
            </div>
            {work.error ? (
              <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
                {work.error}
              </p>
            ) : work.finished && work.saved ? (
              <p className="text-sm text-[var(--color-muted)]">{tr("saves_saved_to", { folder: work.saved })}</p>
            ) : (
              <ProgressBar
                label={tr("captures_progress")}
                value={
                  work.finished
                    ? 100
                    : work.kind === "download" && work.totalBytes > 0
                      ? percent(work.bytes, work.totalBytes)
                      : percent(work.done, work.total)
                }
                tone={work.finished ? "good" : "accent"}
              />
            )}
          </div>
        </Card>
      )}

      <section className="surface-panel p-3 sm:p-4" aria-label={tr("captures_list")}>
        {list.state === "loading" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("captures_looking")}
          </p>
        )}
        {list.state === "error" && (
          <ErrorCard
            error={list.error}
            onRetry={() => void load()}
            action={list.connection ? <OpenConnectionLink onBack={() => void load()} /> : undefined}
          />
        )}
        {list.state === "ok" && list.truncated && (
          <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("captures_truncated")}</p>
        )}
        {list.state === "ok" && shown.length === 0 && (
          <EmptyState
            icon={kind === "photo" ? Images : Film}
            title={tr(kind === "photo" ? "captures_no_screenshots" : "captures_no_videos")}
          />
        )}
        {list.state === "ok" && shown.length > 0 && (
          <ul className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4">
            {shown.map((c) => (
              <CaptureCard
                key={c.path}
                addr={addr}
                cap={c}
                picked={selected.has(c.path)}
                onToggle={() => toggle(c.path)}
                onOpen={() => setViewing(c.path)}
                onDownload={() => void download([c])}
                busy={running}
                date={dateFmt(c.mtime)}
              />
            ))}
          </ul>
        )}
      </section>

      {viewing && shown.some((c) => c.path === viewing) && (
        <CaptureViewer
          addr={addr}
          list={shown}
          path={viewing}
          onMove={setViewing}
          onClose={() => setViewing(null)}
          onDownload={(c) => void download([c])}
          busy={running}
          date={dateFmt}
        />
      )}

      {sharing && (
        <SharePanel
          target={{
            titleId: "",
            title: new Set(sharing.map((c) => c.game)).size === 1 ? sharing[0].game : "",
            addr,
            start: "media",
            captures: sharing,
          }}
          onClose={() => setSharing(null)}
        />
      )}

      {askDelete && (
        <Dialog title={tr("captures_delete_title", { n: askDelete.length })} onClose={() => setAskDelete(null)}>
          <p className="text-sm">{tr("captures_delete_ps4_confirm", { n: askDelete.length })}</p>
          <p className="mt-2 text-xs text-[var(--color-muted)]">{tr("captures_delete_untested")}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setAskDelete(null)}>{tr("cancel")}</Button>
            <Button variant="danger" onClick={() => void removeAll(askDelete)}>
              {tr("delete")}
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  );
}

function CaptureCard({
  addr,
  cap,
  picked,
  onToggle,
  onOpen,
  onDownload,
  busy,
  date,
}: {
  addr: string;
  cap: Capture;
  picked: boolean;
  onToggle: () => void;
  onOpen: () => void;
  onDownload: () => void;
  busy: boolean;
  date: string;
}) {
  const tr = useTr();
  const [broken, setBroken] = useState(false);
  return (
    <li
      className={clsx(
        "flex flex-col overflow-hidden rounded-[var(--radius-card)] border bg-[var(--color-surface)]",
        picked ? "border-[var(--color-accent-bright)]" : "border-[var(--color-border)]",
      )}
    >
      <div className="relative">
      <button
        type="button"
        onClick={onOpen}
        aria-label={tr("captures_open_name", { name: cap.name })}
        className="relative flex aspect-video w-full items-center justify-center bg-[var(--color-surface-2)]"
      >
        {cap.kind === "photo" && !broken ? (
          <img
            src={captureThumbUrl(addr, cap.path)}
            alt=""
            loading="lazy"
            decoding="async"
            className="h-full w-full object-cover"
            onError={() => setBroken(true)}
          />
        ) : cap.kind === "photo" ? (
          <ImageOff className="h-8 w-8 text-[var(--color-muted)]" aria-hidden />
        ) : (
          <Film className="h-8 w-8 text-[var(--color-muted)]" aria-hidden />
        )}
        {cap.location === "usb" && (
          <span className="absolute end-2 top-2 rounded bg-black/50 p-0.5 text-white" title={tr("captures_on_usb")}>
            <Usb className="h-4 w-4" aria-hidden />
          </span>
        )}
      </button>
      <button
        type="button"
        onClick={onToggle}
        aria-pressed={picked}
        aria-label={tr("captures_pick_name", { name: cap.name })}
        className="absolute start-1 top-1 rounded bg-black/50 p-1.5 text-white"
      >
        {picked ? <SquareCheck className="h-4 w-4" aria-hidden /> : <Square className="h-4 w-4" aria-hidden />}
      </button>
      </div>
      <div className="flex items-start gap-2 p-2">
        <div className="min-w-0 flex-1 text-xs">
          <p className="truncate font-medium" dir="auto" title={cap.name}>
            {cap.name}
          </p>
          <p className="truncate text-[var(--color-muted)]" dir="auto">
            {cap.game || tr("captures_no_game")}
          </p>
          <p className="text-[var(--color-muted)]">
            {formatBytes(cap.size)}
            {date && ` · ${date}`}
          </p>
        </div>
        <Button
          variant="ghost"
          className="px-2"
          disabled={busy}
          onClick={onDownload}
          aria-label={tr("download_name", { name: cap.name })}
          title={tr("download")}
        >
          <Download className="h-4 w-4" aria-hidden />
        </Button>
      </div>
    </li>
  );
}

/** One capture large: a screenshot, or a clip that plays. Left and Right (or the buttons) go to the
 *  previous and next one of the list shown. */
function CaptureViewer({
  addr,
  list,
  path,
  onMove,
  onClose,
  onDownload,
  busy,
  date,
}: {
  addr: string;
  list: Capture[];
  path: string;
  onMove: (path: string) => void;
  onClose: () => void;
  onDownload: (c: Capture) => void;
  busy: boolean;
  date: (mtime: number) => string;
}) {
  const tr = useTr();
  const at = Math.max(0, list.findIndex((c) => c.path === path));
  const cap = list[at];
  const [broken, setBroken] = useState(false);
  /** A share on its way to the phone's share sheet (percent of it here), or why it failed. */
  const [share, setShare] = useState<{ pct: number } | { error: string } | null>(null);
  const sharing = useRef<AbortController | null>(null);
  const go = useCallback(
    (step: number) => {
      const i = stepIndex(at, step, list.length);
      if (i >= 0 && list[i]) onMove(list[i].path);
    },
    [at, list, onMove],
  );
  useEffect(() => setBroken(false), [path]);
  useEffect(() => {
    setShare(null);
    // Another capture on show, or the viewer closed: what was on its way is not wanted any more.
    return () => sharing.current?.abort();
  }, [path]);
  const shareOut = async (c: Capture) => {
    const stop = new AbortController();
    sharing.current = stop;
    setShare({ pct: 0 });
    logAction("captures: share from the phone");
    try {
      await shareCapture(
        captureFileUrl(addr, c.path, true),
        c.name,
        (done) => {
          if (!stop.signal.aborted) setShare({ pct: percent(done, c.size) });
        },
        stop.signal,
      );
      if (!stop.signal.aborted) setShare(null);
    } catch (e) {
      if (!stop.signal.aborted) setShare({ error: errorText(tr, e) });
    }
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "VIDEO" || t.tagName === "INPUT" || t.tagName === "SELECT")) return;
      const rtl = document.documentElement.dir === "rtl";
      if (e.key === "ArrowRight") go(rtl ? -1 : 1);
      else if (e.key === "ArrowLeft") go(rtl ? 1 : -1);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [go]);
  if (!cap) return null;
  const when = date(cap.mtime);
  return (
    <Dialog title={cap.name} onClose={onClose} wide>
      <div className="flex flex-col gap-3" data-testid="capture-viewer">
        <div className="flex max-h-[70dvh] items-center justify-center overflow-hidden rounded-[var(--radius-card)] bg-black">
          {broken ? (
            <p role="alert" className="flex flex-col items-center gap-3 p-8 text-center text-sm text-white">
              <ImageOff className="h-10 w-10" aria-hidden />
              {tr(cap.kind === "video" ? "captures_clip_unplayable" : "files_preview_broken")}
            </p>
          ) : cap.kind === "video" ? (
            // playsInline: an iPhone would take the whole screen.
            <video
              key={cap.path}
              src={captureFileUrl(addr, cap.path)}
              controls
              playsInline
              className="max-h-[70dvh] w-full"
              onError={() => setBroken(true)}
            />
          ) : (
            <img
              key={cap.path}
              src={captureFileUrl(addr, cap.path)}
              alt={cap.name}
              className="max-h-[70dvh] w-auto object-contain"
              onError={() => setBroken(true)}
            />
          )}
        </div>
        <p className="text-xs text-[var(--color-muted)]" dir="auto">
          {(cap.game || tr("captures_no_game")) + " · " + formatBytes(cap.size) + (when ? ` · ${when}` : "")}
          {" · "}
          {tr("captures_viewer_position", { n: at + 1, total: list.length })}
        </p>
        {share && "error" in share && <ErrorCard words={share.error} onDismiss={() => setShare(null)} />}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex gap-2">
            <Button onClick={() => go(-1)} disabled={list.length < 2} aria-label={tr("captures_previous")}>
              <ChevronLeft className="h-4 w-4 rtl:rotate-180" aria-hidden />
              <span className="max-sm:sr-only">{tr("captures_previous")}</span>
            </Button>
            <Button onClick={() => go(1)} disabled={list.length < 2} aria-label={tr("captures_next")}>
              <span className="max-sm:sr-only">{tr("captures_next")}</span>
              <ChevronRight className="h-4 w-4 rtl:rotate-180" aria-hidden />
            </Button>
          </div>
          <div className="flex flex-wrap justify-end gap-2">
            {canShareCaptures() && (
              <Button
                onClick={() => void shareOut(cap)}
                loading={!!share && "pct" in share}
                leftIcon={<Share2 className="h-4 w-4" aria-hidden />}
                data-testid="capture-share"
              >
                {tr("share_go")}
                {share && "pct" in share && <span dir="ltr">{`${Math.round(share.pct)}%`}</span>}
              </Button>
            )}
            <Button onClick={() => onDownload(cap)} disabled={busy}>
              <Download className="h-4 w-4" aria-hidden />
              {tr("download")}
            </Button>
            {/* A phone has the window's own X, and no room for a second one. */}
            <Button variant="ghost" onClick={onClose} className="phone:hidden">
              {tr("close")}
            </Button>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
