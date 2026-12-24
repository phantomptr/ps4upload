/**
 * The web UI's way to pick files from this device (a browser has no paths): Choose files (and a
 * folder), sent to the engine first with a progress line; the engine's copies are then uploaded or
 * installed. Typing a path on the engine's computer stays as the second way.
 */
import { useRef, useState, type ReactNode } from "react";
import { FilePlus, FolderInput } from "lucide-react";
import { stageFiles, type Staged } from "../lib/browserUpload";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { ProgressBar } from "./ProgressBar";

export interface BrowserPicker {
  pickFiles: () => void;
  pickFolder: () => void;
  /** Files from elsewhere (dropped on the page), one group after another. */
  send: (groups: readonly File[][]) => Promise<void>;
  busy: boolean;
  /** The hidden file fields: rendered once. */
  inputs: ReactNode;
  /** How far the files are, or why they did not get there; null otherwise. */
  status: ReactNode;
}

/** Picking files from this device, for a screen with its own buttons (Files' toolbar). */
export function useBrowserPick({ accept, folder = false, onStaged }: { accept?: string; folder?: boolean; onStaged: (s: Staged) => void }): BrowserPicker {
  const tr = useTr();
  const filesInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  const send = async (groups: readonly File[][]) => {
    if (progress !== null || !groups.some((g) => g.length > 0)) return;
    setError(null);
    setProgress(0);
    try {
      for (const files of groups) if (files.length > 0) onStaged(await stageFiles(files, setProgress));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setProgress(null);
      if (filesInput.current) filesInput.current.value = "";
      if (folderInput.current) folderInput.current.value = "";
    }
  };
  const busy = progress !== null;
  const hidden = { type: "file", className: "hidden", "aria-hidden": true, tabIndex: -1 } as const;
  return {
    pickFiles: () => filesInput.current?.click(),
    pickFolder: () => folderInput.current?.click(),
    send,
    busy,
    inputs: (
      <>
        <input ref={filesInput} {...hidden} multiple accept={accept} onChange={(e) => void send([Array.from(e.target.files ?? [])])} />
        {folder && (
          <input
            ref={folderInput}
            {...hidden}
            {...({ webkitdirectory: "", directory: "" } as Record<string, string>)}
            onChange={(e) => void send([Array.from(e.target.files ?? [])])}
          />
        )}
      </>
    ),
    status: busy ? (
      <div className="w-full max-w-md" data-testid="browser-pick-progress">
        <ProgressBar value={Math.round((progress ?? 0) * 100)} label={tr("browser_pick_sending")} />
        <p className="mt-1 text-center text-xs text-[var(--color-muted)]">{tr("browser_pick_sending")}</p>
      </div>
    ) : error ? (
      <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
        {error}
      </p>
    ) : null,
  };
}

export function BrowserPick({
  accept,
  folder = false,
  onStaged,
}: {
  /** The picker's file types (".pkg"); any file when left out. */
  accept?: string;
  /** Offer a folder too. */
  folder?: boolean;
  onStaged: (s: Staged) => void;
}) {
  const tr = useTr();
  const picker = useBrowserPick({ accept, folder, onStaged });
  return (
    <div className="flex flex-col items-center gap-2" data-testid="browser-pick">
      <div className="flex flex-wrap justify-center gap-2">
        <Button variant="primary" size="lg" disabled={picker.busy} leftIcon={<FilePlus className="h-4 w-4" aria-hidden />} onClick={picker.pickFiles}>
          {tr("browser_pick_files")}
        </Button>
        {folder && (
          <Button size="lg" disabled={picker.busy} leftIcon={<FolderInput className="h-4 w-4" aria-hidden />} onClick={picker.pickFolder}>
            {tr("browser_pick_folder")}
          </Button>
        )}
      </div>
      {picker.inputs}
      {picker.status}
      {!picker.busy && <p className="max-w-xl text-center text-xs text-[var(--color-muted)]">{tr("browser_pick_hint")}</p>}
    </div>
  );
}
