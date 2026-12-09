/**
 * The web UI's way to pick files from this device (a browser has no paths): Choose files (and a
 * folder, for Files), sent to the engine first with a progress line; the engine's copies are
 * then uploaded or installed. Typing a path on the engine's computer stays as the second way.
 */
import { useRef, useState } from "react";
import { FilePlus, FolderInput } from "lucide-react";
import { stageFiles, type Staged } from "../lib/browserUpload";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { ProgressBar } from "./ProgressBar";

export function BrowserPick({
  accept,
  folder = false,
  onStaged,
}: {
  /** The picker's file types (".pkg"); any file when left out. */
  accept?: string;
  /** Offer a folder too (Files). */
  folder?: boolean;
  onStaged: (s: Staged) => void;
}) {
  const tr = useTr();
  const filesInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  const go = async (list: FileList | null) => {
    const files = list ? Array.from(list) : [];
    if (files.length === 0) return;
    setError(null);
    setProgress(0);
    try {
      onStaged(await stageFiles(files, setProgress));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setProgress(null);
      if (filesInput.current) filesInput.current.value = "";
      if (folderInput.current) folderInput.current.value = "";
    }
  };

  const busy = progress !== null;
  return (
    <div className="flex flex-col items-center gap-2" data-testid="browser-pick">
      <div className="flex flex-wrap justify-center gap-2">
        <Button variant="primary" size="lg" disabled={busy} leftIcon={<FilePlus className="h-4 w-4" aria-hidden />} onClick={() => filesInput.current?.click()}>
          {tr("browser_pick_files")}
        </Button>
        {folder && (
          <Button size="lg" disabled={busy} leftIcon={<FolderInput className="h-4 w-4" aria-hidden />} onClick={() => folderInput.current?.click()}>
            {tr("browser_pick_folder")}
          </Button>
        )}
      </div>
      <input ref={filesInput} type="file" multiple accept={accept} className="hidden" aria-hidden tabIndex={-1} onChange={(e) => void go(e.target.files)} />
      {folder && (
        <input
          ref={folderInput}
          type="file"
          className="hidden"
          aria-hidden
          tabIndex={-1}
          {...({ webkitdirectory: "", directory: "" } as Record<string, string>)}
          onChange={(e) => void go(e.target.files)}
        />
      )}
      {busy && (
        <div className="w-full max-w-md">
          <ProgressBar value={Math.round((progress ?? 0) * 100)} label={tr("browser_pick_sending")} />
          <p className="mt-1 text-center text-xs text-[var(--color-muted)]">{tr("browser_pick_sending")}</p>
        </div>
      )}
      {!busy && <p className="max-w-xl text-center text-xs text-[var(--color-muted)]">{tr("browser_pick_hint")}</p>}
      {error && (
        <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </div>
  );
}
