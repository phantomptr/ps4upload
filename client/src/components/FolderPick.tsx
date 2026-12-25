/**
 * One folder, picked: on this device (its own file window in the app, the engine's folders in a
 * browser and on an iPhone) or on a PS4.
 *
 *   const picker = useFolderPick();
 *   const path = await picker.pickHere(title);        // or picker.pickOnPs4(addr, title)
 *   … {picker.dialog}
 *
 * Both answer null when nothing was picked.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowUp, Folder, HardDrive, Loader2 } from "lucide-react";
import { getVolumes, listDir, type FsEntry, type Volume } from "../api/engine";
import { canPickFolder, pickSaveFolder } from "../lib/desktop";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { join, parent } from "../lib/ps4Path";
import { useTr } from "../state/lang";
import { BrowseDialog } from "./BrowseEngine";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";

type Ask = { title: string; addr: string | null; done: (path: string | null) => void };

export function useFolderPick(): {
  pickHere: (title: string) => Promise<string | null>;
  pickOnPs4: (addr: string, title: string) => Promise<string | null>;
  dialog: ReactNode;
} {
  const [ask, setAsk] = useState<Ask | null>(null);
  const open = useRef<Ask | null>(null);
  const show = useCallback(
    (addr: string | null, title: string) =>
      new Promise<string | null>((done) => {
        // One at a time: a second question answers the first with nothing.
        open.current?.done(null);
        const next: Ask = { title, addr, done };
        open.current = next;
        setAsk(next);
      }),
    [],
  );
  // Leaving the page closes the window and answers its question with nothing. Left open, it was there
  // again on the way back, and a folder picked in it went nowhere.
  useEffect(
    () => () => {
      open.current?.done(null);
      open.current = null;
      setAsk(null);
    },
    [],
  );
  const end = (path: string | null) => {
    open.current = null;
    ask?.done(path);
    setAsk(null);
  };
  const pickHere = useCallback((title: string) => (canPickFolder() ? pickSaveFolder(title) : show(null, title)), [show]);
  const pickOnPs4 = useCallback((addr: string, title: string) => show(addr, title), [show]);
  return {
    pickHere,
    pickOnPs4,
    dialog: !ask ? null : ask.addr === null ? (
      <BrowseDialog kind="folder" onClose={() => end(null)} onPick={end} />
    ) : (
      <Ps4FolderDialog key={ask.addr} addr={ask.addr} title={ask.title} onClose={() => end(null)} onPick={end} />
    ),
  };
}

type Listing = { state: "loading" } | { state: "ok"; folders: FsEntry[] } | { state: "failed"; text: string };

/** Pages of a folder read at most: its folders, not its files, are what is looked for. */
const MAX_PAGES = 20;

/** A folder on a PS4, browsed from `start` ("/data" by default). `confirmLabel` names the button;
 *  `note` says what picking a folder does (`bad`: it can't be picked). */
export function Ps4FolderDialog({
  addr,
  title,
  onClose,
  onPick,
  start = "/data",
  confirmLabel,
  note,
}: {
  addr: string;
  title: string;
  onClose: () => void;
  onPick: (path: string) => void;
  start?: string;
  confirmLabel?: string;
  note?: (path: string) => { text: string; bad: boolean } | null;
}) {
  const tr = useTr();
  const [path, setPath] = useState(start);
  const [again, setAgain] = useState(0);
  const [drives, setDrives] = useState<Volume[]>([]);
  const [listing, setListing] = useState<Listing>({ state: "loading" });

  useEffect(() => {
    let alive = true;
    getVolumes(addr).then(
      (v) => alive && setDrives(v.filter((d) => d.writable)),
      () => {
        // Without them the folders of /data are still there to pick from.
      },
    );
    return () => {
      alive = false;
    };
  }, [addr]);
  useEffect(() => {
    let alive = true;
    setListing({ state: "loading" });
    const read = async () => {
      const folders: FsEntry[] = [];
      for (let page = 0, offset = 0; page < MAX_PAGES; page++) {
        const l = await listDir(addr, path, offset);
        folders.push(...l.entries.filter((e) => e.kind === "dir" && !e.name.startsWith(".")));
        if (!l.more || l.entries.length === 0) break;
        offset += l.entries.length;
      }
      return folders.sort((a, b) => a.name.localeCompare(b.name));
    };
    read().then(
      (folders) => alive && setListing({ state: "ok", folders }),
      (e: unknown) => alive && setListing({ state: "failed", text: errorText(tr, e) }),
    );
    return () => {
      alive = false;
    };
  }, [addr, path, again, tr]);

  const roots = [...new Set(["/data", ...drives.map((d) => d.path).filter((p) => p.startsWith("/mnt/"))])];
  const freeOf = (r: string) => drives.find((d) => d.path === r || (r === "/data" && d.path === "/user"))?.free;
  const up = roots.includes(path) ? null : parent(path);
  const said = note?.(path) ?? null;
  return (
    <Dialog
      title={title}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tr("cancel")}
          </Button>
          <Button
            variant="primary"
            disabled={listing.state !== "ok" || !!said?.bad}
            onClick={() => onPick(path)}
            data-testid="ps4-use-folder"
          >
            {confirmLabel ?? tr("auto_backup_use_folder")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3" data-testid="ps4-folder-dialog">
        <div className="flex flex-wrap gap-1.5">
          {roots.map((r) => (
            <button key={r} type="button" className="chip min-h-9 gap-1.5 px-3 text-xs" aria-pressed={path === r || path.startsWith(`${r}/`)} onClick={() => setPath(r)}>
              <HardDrive size={13} aria-hidden />
              <span dir="ltr">{r}</span>
              {freeOf(r) !== undefined && (
                <span className="text-[var(--color-muted)]">{tr("drive_free_short", { size: formatBytes(freeOf(r) ?? 0) })}</span>
              )}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-2 rounded-full border border-[var(--glass-edge)] px-2 py-1">
          <button
            type="button"
            className="icon-orb-button h-8 w-8"
            aria-label={tr("sources_up")}
            title={tr("sources_up")}
            disabled={up === null}
            onClick={() => up !== null && setPath(up)}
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
        {listing.state === "ok" && listing.folders.length === 0 && <p className="text-sm text-[var(--color-muted)]">{tr("folder_empty")}</p>}
        {listing.state === "ok" && listing.folders.length > 0 && (
          <ul className="flex max-h-[50vh] flex-col overflow-y-auto">
            {listing.folders.map((e) => (
              <li key={e.name}>
                <button
                  type="button"
                  className="flex min-h-10 w-full items-center gap-2 rounded-[var(--radius-field)] px-2 text-start text-sm hover:bg-[var(--color-surface-3)]"
                  onClick={() => setPath(join(path, e.name))}
                >
                  <Folder size={15} className="shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
                  <span className="truncate" dir="auto">
                    {e.name}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
        {said && (
          <p
            role={said.bad ? "alert" : undefined}
            data-testid="ps4-folder-note"
            className={`rounded-[var(--radius-field)] border px-3 py-2 text-sm break-words ${
              said.bad ? "border-[var(--color-bad)] text-[var(--color-bad)]" : "border-[var(--color-border)]"
            }`}
          >
            {said.text}
          </p>
        )}
      </div>
    </Dialog>
  );
}
