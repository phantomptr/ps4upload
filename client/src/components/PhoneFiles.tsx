/**
 * The Android app's own file window: the phone's storage, SD cards and USB drives, read where
 * they are (lib/androidStorage.ts). Opened by lib/desktop's pick functions; mounted once, in the
 * shell. Without storage access it asks for it, and offers the phone's own file window instead,
 * which copies what is picked into the app.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowDownAZ, ArrowUp, ClockArrowDown, File, Folder, Loader2, Lock } from "lucide-react";
import { listLocalDir, type LocalEntry } from "../api/engine";
import { requestStorage, storageGranted, storageRoots, storageUsesPrompt } from "../lib/androidStorage";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { parseLocalSort, sortLocal, type LocalSort } from "../lib/localSort";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useTr } from "../state/lang";
import { usePhonePicker, type PhonePick } from "../state/phonePicker";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";

const DIR_KEY = "ps4upload.phoneFiles.dir.v1";
const SORT_KEY = "ps4upload.phoneFiles.sort.v1";

/** Whether a file can be picked: its kind is one of those asked for. */
export function kindFits(name: string, extensions?: readonly string[]): boolean {
  if (!extensions || extensions.length === 0) return true;
  const dot = name.lastIndexOf(".");
  return dot > 0 && extensions.includes(name.slice(dot + 1).toLowerCase());
}

/** The folder above, never above the storage it is in. */
export function folderAbove(path: string, roots: readonly string[]): string | null {
  const at = path.replace(/\/+$/, "");
  if (!at || roots.includes(at)) return null;
  const up = at.slice(0, at.lastIndexOf("/"));
  return up || null;
}

export function PhoneFiles() {
  const pending = usePhonePicker((s) => s.pending);
  const settle = usePhonePicker((s) => s.settle);
  if (!pending) return null;
  return <PhoneFilesDialog pick={pending} settle={settle} />;
}

type Listing = { state: "loading" } | { state: "ok"; entries: LocalEntry[] } | { state: "failed"; text: string };

function PhoneFilesDialog({ pick, settle }: { pick: PhonePick; settle: (answer: string[] | null) => void }) {
  const tr = useTr();
  const [granted, setGranted] = useState(storageGranted);
  const [roots, setRoots] = useState(storageRoots);
  const [path, setPathState] = useState(() => safeGetItem(DIR_KEY) || roots[0] || "");
  const [listing, setListing] = useState<Listing>({ state: "loading" });
  const [picked, setPicked] = useState<string[]>([]);
  const [sort, setSort] = useState<LocalSort>(() => parseLocalSort(safeGetItem(SORT_KEY)));

  /** The folder it opened in. */
  const opened = useRef(path);
  const setPath = (p: string) => {
    opened.current = "";
    setPathState(p);
    safeSetItem(DIR_KEY, p);
  };

  // Back from Settings, or the prompt answered.
  const look = useCallback(() => {
    if (document.visibilityState !== "visible") return;
    setGranted(storageGranted());
    const now = storageRoots();
    setRoots((was) => (was.join() === now.join() ? was : now));
    setPathState((p) => p || now[0] || "");
  }, []);
  useEffect(() => {
    document.addEventListener("visibilitychange", look);
    window.addEventListener("focus", look);
    return () => {
      document.removeEventListener("visibilitychange", look);
      window.removeEventListener("focus", look);
    };
  }, [look]);

  const load = useCallback(
    (p: string) => {
      let gone = false;
      setListing({ state: "loading" });
      listLocalDir(p, false, { quiet: true }).then(
        (r) => {
          if (!gone) setListing({ state: "ok", entries: r.entries });
        },
        (e: unknown) => {
          if (gone) return;
          // The folder open last time is gone: start again at the top.
          if (opened.current === p && roots[0] && p !== roots[0]) setPathState(roots[0]);
          else setListing({ state: "failed", text: errorText(tr, e) });
        },
      );
      return () => {
        gone = true;
      };
    },
    [roots, tr],
  );
  useEffect(() => (granted && path ? load(path) : undefined), [granted, path, load]);

  const join = (name: string) => `${path.replace(/\/+$/, "")}/${name}`;
  const files = pick.mode === "file";
  const ticks = (e: LocalEntry) => pick.multiple === true && (files ? e.kind === "file" : e.kind === "dir");
  const toggle = (p: string) => setPicked((l) => (l.includes(p) ? l.filter((x) => x !== p) : [...l, p]));
  const up = folderAbove(path, roots);

  if (!granted) {
    return (
      <Dialog
        title={pick.title}
        onClose={() => settle([])}
        footer={
          <>
            {files && <Button onClick={() => settle(null)}>{tr("picker_system")}</Button>}
            <Button variant="primary" onClick={requestStorage} data-testid="phone-files-allow">
              {tr(storageUsesPrompt() ? "picker_allow" : "picker_open_settings")}
            </Button>
          </>
        }
      >
        <div className="flex flex-col items-center gap-3 py-4 text-center" data-testid="phone-files-grant">
          <Lock size={28} className="text-[var(--color-muted)]" aria-hidden />
          <p className="font-medium">{tr("picker_grant_title")}</p>
          <p className="text-sm text-[var(--color-muted)]">
            {tr(storageUsesPrompt() ? "picker_grant_hint_prompt" : "picker_grant_hint")}
          </p>
          <Button variant="ghost" size="sm" onClick={look}>
            {tr("picker_retry")}
          </Button>
        </div>
      </Dialog>
    );
  }

  const shown =
    listing.state === "ok" ? sortLocal(listing.entries, sort).filter((e) => e.kind === "dir" || (files && kindFits(e.name, pick.extensions))) : [];
  return (
    <Dialog
      title={pick.title}
      onClose={() => settle([])}
      footer={
        (pick.multiple || !files) && (
          <>
            <span className="me-auto min-w-0 flex-1 basis-40 text-xs text-[var(--color-muted)]">
              {files ? tr("picker_tick_hint") : <span dir="ltr">{path}</span>}
            </span>
            {picked.length > 0 ? (
              <Button variant="primary" onClick={() => settle(picked)}>
                {tr("picker_add_selected", { count: picked.length })}
              </Button>
            ) : (
              !files && (
                <Button variant="primary" onClick={() => settle([path])}>
                  {tr("picker_use_folder")}
                </Button>
              )
            )}
          </>
        )
      }
    >
      <div className="flex flex-col gap-3" data-testid="phone-files">
        {roots.length > 1 && (
          <div className="flex flex-wrap gap-1.5">
            {roots.map((r) => (
              <button key={r} type="button" className="chip min-h-9 px-3 text-xs" aria-pressed={path === r} onClick={() => setPath(r)} dir="ltr">
                {r}
              </button>
            ))}
          </div>
        )}
        <div className="flex items-center gap-2">
          <button type="button" className="icon-orb-button h-9 w-9 shrink-0" aria-label={tr("sources_up")} disabled={!up} onClick={() => up && setPath(up)}>
            <ArrowUp size={16} aria-hidden />
          </button>
          <span className="min-w-0 flex-1 truncate font-mono text-xs" dir="ltr" title={path}>
            {path}
          </span>
          <button
            type="button"
            className="chip min-h-9 shrink-0 gap-1 px-3 text-xs"
            onClick={() => {
              const next = sort === "name" ? "newest" : "name";
              setSort(next);
              safeSetItem(SORT_KEY, next);
            }}
          >
            {sort === "name" ? <ArrowDownAZ size={14} aria-hidden /> : <ClockArrowDown size={14} aria-hidden />}
            {tr(sort === "name" ? "sort_az" : "sort_newest")}
          </button>
        </div>
        {listing.state === "loading" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
        {listing.state === "failed" && <ErrorCard words={listing.text} onRetry={() => void load(path)} />}
        {listing.state === "ok" && shown.length === 0 && <p className="text-sm text-[var(--color-muted)]">{tr("folder_empty")}</p>}
        <ul className="flex max-h-[50vh] flex-col overflow-y-auto">
          {shown.map((e) => {
            const full = join(e.name);
            const Icon = e.kind === "dir" ? Folder : File;
            return (
              <li key={e.name} className="flex items-center gap-2">
                {ticks(e) && (
                  <input
                    type="checkbox"
                    className="h-5 w-5 shrink-0 accent-[var(--color-accent)]"
                    checked={picked.includes(full)}
                    onChange={() => toggle(full)}
                    aria-label={tr("files_select_name", { name: e.name })}
                  />
                )}
                <button
                  type="button"
                  className="flex min-h-11 min-w-0 flex-1 items-center gap-2 rounded-[var(--radius-field)] px-1.5 text-start text-sm hover:bg-[var(--color-surface-3)]"
                  onClick={() => {
                    if (e.kind === "dir") setPath(full);
                    else if (pick.multiple) toggle(full);
                    else settle([full]);
                  }}
                >
                  <Icon size={18} className={`shrink-0 ${e.kind === "dir" ? "text-[var(--color-accent-bright)]" : "text-[var(--color-muted)]"}`} aria-hidden />
                  <span className="min-w-0 flex-1 truncate" dir="auto">
                    {e.name}
                  </span>
                  {e.kind === "file" && (
                    <span className="shrink-0 text-xs tabular-nums text-[var(--color-muted)]" dir="ltr">
                      {formatBytes(e.size)}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </Dialog>
  );
}
