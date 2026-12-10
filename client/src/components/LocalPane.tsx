/**
 * Files › This computer: the engine's computer beside the PS4, as on the sibling app. Pick files
 * or folders here and upload them into the PS4 folder open on the right. Only names, sizes and
 * times are read here (GET /api/local/list).
 */
import { useCallback, useEffect, useState } from "react";
import { ArrowDownAZ, ArrowUp, ClockArrowDown, File, Folder, HardDrive, Home, Loader2, Monitor, Upload } from "lucide-react";
import { listLocalDir, listLocalRoots, type LocalEntry, type LocalRoot } from "../api/engine";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { parseLocalSort, sortLocal, type LocalSort } from "../lib/localSort";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { ErrorCard } from "./ErrorCard";

const PATH_KEY = "ps4upload.files.localPath.v1";
const SORT_KEY = "ps4upload.files.localSort.v1";

/** `dir` joined with `name` in the computer's own spelling (a Windows path has backslashes). */
export function localJoin(dir: string, name: string): string {
  const sep = /^[A-Za-z]:\\/.test(dir) || (dir.includes("\\") && !dir.includes("/")) ? "\\" : "/";
  return dir.endsWith(sep) ? dir + name : dir + sep + name;
}

type Listing =
  | { state: "loading" }
  | { state: "ok"; path: string; parent: string | null; entries: LocalEntry[] }
  | { state: "failed"; text: string };

export function LocalPane({ dest, onUpload }: { dest: string; onUpload: (paths: string[]) => void }) {
  const tr = useTr();
  const [roots, setRoots] = useState<LocalRoot[]>([]);
  const [path, setPathState] = useState<string>(() => safeGetItem(PATH_KEY) ?? "");
  const [listing, setListing] = useState<Listing>({ state: "loading" });
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [sort, setSortState] = useState<LocalSort>(() => parseLocalSort(safeGetItem(SORT_KEY)));
  const setSort = (by: LocalSort) => {
    setSortState(by);
    safeSetItem(SORT_KEY, by);
  };

  const setPath = (p: string) => {
    setPathState(p);
    safeSetItem(PATH_KEY, p);
    setPicked(new Set());
  };

  useEffect(() => {
    let gone = false;
    listLocalRoots({ quiet: true }).then(
      (r) => {
        if (gone) return;
        setRoots(r);
        setPathState((p) => p || r[0]?.path || "");
      },
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, []);

  const load = useCallback(
    (p: string) => {
      if (!p) return () => undefined;
      let gone = false;
      setListing({ state: "loading" });
      listLocalDir(p, false, { quiet: true }).then(
        (r) => {
          if (!gone) setListing({ state: "ok", path: r.path, parent: r.parent, entries: r.entries });
        },
        (e: unknown) => {
          if (!gone) setListing({ state: "failed", text: errorText(tr, e) });
        },
      );
      return () => {
        gone = true;
      };
    },
    [tr],
  );
  useEffect(() => load(path), [path, load]);

  const toggle = (name: string) =>
    setPicked((s) => {
      const n = new Set(s);
      if (n.has(name)) n.delete(name);
      else n.add(name);
      return n;
    });
  const send = () => {
    if (listing.state !== "ok" || picked.size === 0) return;
    onUpload([...picked].map((n) => localJoin(listing.path, n)));
    setPicked(new Set());
  };

  const rootIcon = (k: LocalRoot["kind"]) => (k === "home" ? Home : k === "drive" ? HardDrive : Folder);

  return (
    <section
      className="flex min-w-0 flex-col gap-3 rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-3"
      aria-label={tr("files_this_computer")}
      data-testid="local-pane"
    >
      <h2 className="flex items-center gap-2 text-sm font-semibold">
        <Monitor size={16} aria-hidden />
        {tr("files_this_computer")}
      </h2>
      {roots.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {roots.map((r) => {
            const Icon = rootIcon(r.kind);
            return (
              <button
                key={r.path}
                type="button"
                className="chip min-h-8 gap-1.5 px-3 text-xs"
                aria-pressed={path === r.path}
                onClick={() => setPath(r.path)}
                title={r.path}
              >
                <Icon size={13} aria-hidden />
                {r.name}
              </button>
            );
          })}
        </div>
      )}
      <div className="flex items-center gap-2 rounded-full border border-[var(--glass-edge)] px-2 py-1">
        <button
          type="button"
          className="icon-orb-button h-7 w-7"
          aria-label={tr("sources_up")}
          disabled={listing.state !== "ok" || !listing.parent}
          onClick={() => listing.state === "ok" && listing.parent && setPath(listing.parent)}
        >
          <ArrowUp size={14} aria-hidden />
        </button>
        <span className="min-w-0 flex-1 truncate font-mono text-xs" dir="ltr" title={path}>
          {path}
        </span>
        <button
          type="button"
          className="chip min-h-7 shrink-0 gap-1 px-3 text-xs"
          onClick={() => setSort(sort === "name" ? "newest" : "name")}
          data-testid="local-sort"
        >
          {sort === "name" ? <ArrowDownAZ size={13} aria-hidden /> : <ClockArrowDown size={13} aria-hidden />}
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
      {listing.state === "ok" && (
        <>
          {listing.entries.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("folder_empty")}</p>
          ) : (
            <ul className="flex max-h-[60vh] flex-col overflow-y-auto">
              {sortLocal(listing.entries, sort).map((e) => (
                <li key={e.name} className="flex items-center gap-2 rounded-[var(--radius-field)] px-1.5 py-1 hover:bg-[var(--color-surface-3)]">
                  <input
                    type="checkbox"
                    checked={picked.has(e.name)}
                    onChange={() => toggle(e.name)}
                    aria-label={tr("files_select_name", { name: e.name })}
                    className="accent-[var(--color-accent)]"
                  />
                  {e.kind === "dir" ? (
                    <button
                      type="button"
                      className="flex min-w-0 flex-1 items-center gap-2 text-start text-sm"
                      onClick={() => setPath(localJoin(listing.path, e.name))}
                    >
                      <Folder size={15} className="shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
                      <span className="truncate" dir="auto">
                        {e.name}
                      </span>
                    </button>
                  ) : (
                    <span className="flex min-w-0 flex-1 items-center gap-2 text-sm">
                      <File size={15} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
                      <span className="truncate" dir="auto">
                        {e.name}
                      </span>
                    </span>
                  )}
                  {e.kind === "file" && (
                    <span className="shrink-0 text-xs tabular-nums text-[var(--color-muted)]" dir="ltr">
                      {formatBytes(e.size)}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          )}
          <Button
            variant="primary"
            disabled={picked.size === 0}
            onClick={send}
            leftIcon={<Upload className="h-4 w-4" aria-hidden />}
            data-testid="local-upload"
          >
            {picked.size === 0 ? tr("files_pick_to_upload") : tr("files_upload_to", { count: picked.size, dest })}
          </Button>
        </>
      )}
    </section>
  );
}
