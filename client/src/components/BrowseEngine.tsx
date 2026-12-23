/**
 * "Choose…" for a path box where the app has no file window of its own (a browser, a phone): the
 * folders of the computer the engine runs on, to pick one from instead of typing its path.
 */
import { useEffect, useState } from "react";
import { ArrowUp, File, Folder, FolderOpen, HardDrive, Home, Loader2 } from "lucide-react";
import { listLocalDir, listLocalRoots, type LocalEntry, type LocalRoot } from "../api/engine";
import { errorText } from "../lib/errorText";
import { sortLocal } from "../lib/localSort";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";
import { localJoin } from "./LocalPane";

/** The folder last picked from, on this device. */
const LAST_KEY = "ps4upload.browse.last.v1";

export type BrowseKind = "folder" | "file" | "any";

export function BrowseEngine({
  kind,
  /** File names offered (lower case endings, like ".pkg"); any file when left out. */
  types,
  disabled,
  label,
  onPick,
}: {
  /** The button's words ("Choose…" when left out). */
  label?: string;
  kind: BrowseKind;
  types?: readonly string[];
  disabled?: boolean;
  onPick: (path: string) => void;
}) {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button type="button" disabled={disabled} onClick={() => setOpen(true)} leftIcon={<FolderOpen className="h-4 w-4" aria-hidden />} data-testid="browse-engine">
        {label ?? tr("auto_backup_choose")}
      </Button>
      {open && (
        <BrowseDialog
          kind={kind}
          types={types}
          onClose={() => setOpen(false)}
          onPick={(p) => {
            setOpen(false);
            onPick(p);
          }}
        />
      )}
    </>
  );
}

type Listing = { state: "loading" } | { state: "ok"; path: string; parent: string | null; entries: LocalEntry[] } | { state: "failed"; text: string };

export function BrowseDialog({ kind, types, onClose, onPick }: { kind: BrowseKind; types?: readonly string[]; onClose: () => void; onPick: (path: string) => void }) {
  const tr = useTr();
  const [roots, setRoots] = useState<LocalRoot[]>([]);
  const [path, setPath] = useState(() => safeGetItem(LAST_KEY) ?? "");
  const [again, setAgain] = useState(0);
  const [listing, setListing] = useState<Listing>({ state: "loading" });

  useEffect(() => {
    let alive = true;
    listLocalRoots({ quiet: true }).then(
      (r) => {
        if (!alive) return;
        setRoots(r);
        setPath((p) => p || r[0]?.path || "/");
      },
      (e: unknown) => alive && setListing({ state: "failed", text: errorText(tr, e) }),
    );
    return () => {
      alive = false;
    };
  }, [tr, again]);
  useEffect(() => {
    if (!path) return;
    let alive = true;
    setListing({ state: "loading" });
    listLocalDir(path, false, { quiet: true }).then(
      (r) => alive && setListing({ state: "ok", path: r.path, parent: r.parent, entries: r.entries }),
      (e: unknown) => alive && setListing({ state: "failed", text: errorText(tr, e) }),
    );
    return () => {
      alive = false;
    };
  }, [path, tr, again]);

  const pick = (picked: string, folder: string) => {
    safeSetItem(LAST_KEY, folder);
    onPick(picked);
  };
  const shown =
    listing.state === "ok"
      ? sortLocal(listing.entries, "name").filter(
          (e) => e.kind === "dir" || (kind !== "folder" && (!types || types.some((t) => e.name.toLowerCase().endsWith(t)))),
        )
      : [];
  return (
    <Dialog
      title={tr("files_this_computer")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tr("cancel")}
          </Button>
          {kind !== "file" && (
            <Button variant="primary" disabled={listing.state !== "ok"} onClick={() => listing.state === "ok" && pick(listing.path, listing.path)} data-testid="browse-use-folder">
              {tr("auto_backup_use_folder")}
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-3" data-testid="browse-dialog">
        {roots.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {roots.map((r) => {
              const Icon = r.kind === "home" ? Home : r.kind === "drive" ? HardDrive : Folder;
              return (
                <button key={r.path} type="button" className="chip min-h-9 gap-1.5 px-3 text-xs" aria-pressed={path === r.path} onClick={() => setPath(r.path)} title={r.path}>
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
            className="icon-orb-button h-8 w-8"
            aria-label={tr("sources_up")}
            title={tr("sources_up")}
            disabled={listing.state !== "ok" || !listing.parent}
            onClick={() => listing.state === "ok" && listing.parent && setPath(listing.parent)}
          >
            <ArrowUp size={14} aria-hidden />
          </button>
          <span className="min-w-0 flex-1 truncate font-mono text-xs" dir="ltr" title={path}>
            {path}
          </span>
        </div>
        {listing.state === "loading" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
        {listing.state === "failed" && <ErrorCard words={listing.text} onRetry={() => setAgain((n) => n + 1)} />}
        {listing.state === "ok" && shown.length === 0 && <p className="text-sm text-[var(--color-muted)]">{tr("folder_empty")}</p>}
        {listing.state === "ok" && shown.length > 0 && (
          <ul className="flex max-h-[50vh] flex-col overflow-y-auto">
            {shown.map((e) => {
              const full = localJoin(listing.path, e.name);
              const Icon = e.kind === "dir" ? Folder : File;
              return (
                <li key={e.name}>
                  <button
                    type="button"
                    className="flex min-h-10 w-full items-center gap-2 rounded-[var(--radius-field)] px-2 text-start text-sm hover:bg-[var(--color-surface-3)]"
                    onClick={() => (e.kind === "dir" ? setPath(full) : pick(full, listing.path))}
                  >
                    <Icon size={15} className={`shrink-0 ${e.kind === "dir" ? "text-[var(--color-accent-bright)]" : "text-[var(--color-muted)]"}`} aria-hidden />
                    <span className="truncate" dir="auto">
                      {e.name}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </Dialog>
  );
}
