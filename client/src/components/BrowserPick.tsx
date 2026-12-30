/**
 * The web UI's way to pick files from this device (a browser has no paths): Choose files (and a
 * folder), sent to the engine first with a progress line; the engine's copies are then uploaded or
 * installed. Typing a path on the engine's computer stays as the second way.
 */
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { FilePlus, FolderInput, X } from "lucide-react";
import { NoRoomError, SendCancelled, stageGroups, type KeepWhole } from "../lib/browserUpload";
import { canPickFolder, droppedEntries, groupDropped, type Picked } from "../lib/droppedFiles";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { ProgressBar } from "./ProgressBar";

export interface BrowserPicker {
  pickFiles: () => void;
  pickFolder: () => void;
  /** Files and folders dropped on the page. Called while the drop event lasts. */
  drop: (data: DataTransfer) => void;
  busy: boolean;
  /** The hidden file fields: rendered once. */
  inputs: ReactNode;
  /** How far the files are, or why they did not get there; null otherwise. */
  status: ReactNode;
}

export interface BrowserPickOptions {
  /** The picker's file types (".pkg"); any file when left out. */
  accept?: string;
  /** Offer a folder too. */
  folder?: boolean;
  /** What arrived whole stays when the rest does not; else it is all or nothing. */
  keepWhole?: KeepWhole;
  /** The engine's own paths. `part`: a failure or a cancel kept the rest back. */
  onStaged: (paths: string[], part: boolean) => void;
}

/** Picking files from this device, for a screen with its own buttons (Files' toolbar). */
export function useBrowserPick({ accept, folder = false, keepWhole, onStaged }: BrowserPickOptions): BrowserPicker {
  const tr = useTr();
  const filesInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  const running = useRef<AbortController | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [leftOut, setLeftOut] = useState(false);

  /** `read` gives what was picked: a dropped folder is still to be read through. */
  const send = async (read: (signal: AbortSignal) => Picked | Promise<Picked>) => {
    if (running.current) return;
    const stop = new AbortController();
    running.current = stop;
    setError(null);
    setLeftOut(false);
    setProgress(0);
    try {
      const { groups, emptyFolders } = await read(stop.signal);
      setLeftOut(emptyFolders > 0);
      if (groups.length === 0) return;
      const { paths, error: failed } = await stageGroups(groups, { signal: stop.signal, onProgress: setProgress, keepWhole });
      if (paths.length > 0) onStaged(paths, failed !== null);
      if (failed) throw failed;
    } catch (e) {
      if (e instanceof SendCancelled) return;
      setError(e instanceof NoRoomError ? tr("browser_pick_no_space", { need: formatBytes(e.need), free: formatBytes(e.free) }) : errorText(tr, e));
    } finally {
      running.current = null;
      setProgress(null);
    }
  };
  /** The field is emptied, so the same files can be picked again. */
  const picked = (input: HTMLInputElement, isFolder: boolean) => {
    const files = Array.from(input.files ?? []);
    input.value = "";
    if (files.length > 0) void send(() => ({ groups: [files], emptyFolders: 0 }));
    // A folder without a file in it.
    else if (isFolder) void send(() => ({ groups: [], emptyFolders: 1 }));
  };
  const busy = progress !== null;
  const hidden = { type: "file", className: "hidden", "aria-hidden": true, tabIndex: -1 } as const;
  return {
    pickFiles: () => filesInput.current?.click(),
    pickFolder: () => folderInput.current?.click(),
    drop: (data) => {
      const entries = droppedEntries(data);
      if (entries.length > 0) void send((signal) => groupDropped(entries, signal));
    },
    busy,
    inputs: (
      <>
        <input ref={filesInput} {...hidden} multiple accept={accept} onChange={(e) => picked(e.currentTarget, false)} />
        {folder && (
          <input
            ref={folderInput}
            {...hidden}
            {...({ webkitdirectory: "", directory: "" } as Record<string, string>)}
            onChange={(e) => picked(e.currentTarget, true)}
          />
        )}
      </>
    ),
    status:
      busy || error || leftOut ? (
        <div className="flex w-full max-w-md flex-col items-center gap-2">
          {busy && (
            <div className="w-full" data-testid="browser-pick-progress">
              <ProgressBar value={Math.round((progress ?? 0) * 100)} label={tr("browser_pick_sending")} />
              <p className="mt-1 text-center text-xs text-[var(--color-muted)]">{tr("browser_pick_sending")}</p>
            </div>
          )}
          {busy && (
            <Button size="sm" leftIcon={<X className="h-4 w-4" aria-hidden />} onClick={() => running.current?.abort()}>
              {tr("cancel")}
            </Button>
          )}
          {error && (
            <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
              {error}
            </p>
          )}
          {leftOut && (
            <p role="status" className="text-center text-xs text-[var(--color-warn)]">
              {tr("browser_pick_empty_folders")}
            </p>
          )}
        </div>
      ) : null,
  };
}

/** Takes files dropped anywhere on the page `box` is on, whatever is under the pointer; says
 *  whether some are being dragged over it. With a window open on top, or while files are being
 *  sent, it takes none, and only keeps the browser from opening the file instead of the app. */
export function usePageDrop(box: RefObject<HTMLElement | null>, picker: BrowserPicker, on: boolean): boolean {
  const [over, setOver] = useState(false);
  const latest = useRef(picker);
  useEffect(() => {
    latest.current = picker;
  });
  useEffect(() => {
    if (!on) return;
    const seen = (el: Element | null) => !!el && el.getClientRects().length > 0;
    const mine = (e: DragEvent) => !e.defaultPrevented && !!e.dataTransfer?.types.includes("Files") && seen(box.current);
    const free = () => !latest.current.busy && !Array.from(document.querySelectorAll('[aria-modal="true"]')).some(seen);
    const onOver = (e: DragEvent) => {
      if (!mine(e) || !e.dataTransfer) return;
      e.preventDefault();
      const takes = free();
      e.dataTransfer.dropEffect = takes ? "copy" : "none";
      setOver(takes);
    };
    const onLeave = (e: DragEvent) => {
      if (!e.relatedTarget) setOver(false);
    };
    const onDrop = (e: DragEvent) => {
      setOver(false);
      if (!mine(e) || !e.dataTransfer) return;
      e.preventDefault();
      if (free()) latest.current.drop(e.dataTransfer);
    };
    window.addEventListener("dragover", onOver);
    window.addEventListener("dragleave", onLeave);
    window.addEventListener("drop", onDrop);
    return () => {
      window.removeEventListener("dragover", onOver);
      window.removeEventListener("dragleave", onLeave);
      window.removeEventListener("drop", onDrop);
      setOver(false);
    };
  }, [box, on]);
  return over;
}

export function BrowserPick(options: BrowserPickOptions) {
  return <BrowserPickButtons picker={useBrowserPick(options)} folder={options.folder} />;
}

/** The buttons of a picker the screen holds itself. */
export function BrowserPickButtons({ picker, folder = false, hint }: { picker: BrowserPicker; folder?: boolean; hint?: string }) {
  const tr = useTr();
  return (
    <div className="flex flex-col items-center gap-2" data-testid="browser-pick">
      <div className="flex flex-wrap justify-center gap-2">
        <Button variant="primary" size="lg" disabled={picker.busy} leftIcon={<FilePlus className="h-4 w-4" aria-hidden />} onClick={picker.pickFiles}>
          {tr("browser_pick_files")}
        </Button>
        {folder && canPickFolder() && (
          <Button size="lg" disabled={picker.busy} leftIcon={<FolderInput className="h-4 w-4" aria-hidden />} onClick={picker.pickFolder}>
            {tr("browser_pick_folder")}
          </Button>
        )}
      </div>
      {picker.inputs}
      {picker.status}
      {!picker.busy && <p className="max-w-xl text-center text-xs text-[var(--color-muted)]">{hint ?? tr("browser_pick_hint")}</p>}
    </div>
  );
}
