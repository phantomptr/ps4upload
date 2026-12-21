import { useState, type FormEvent } from "react";
import { Link2, Loader2 } from "lucide-react";
import { createTransfer } from "../../api/engine";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { logAction } from "../../lib/appLog";
import { errorText } from "../../lib/errorText";
import { isWebLink, linkSaveName } from "../../lib/linkName";
import { followTransfers, useActivity } from "../../state/activity";
import { useTr } from "../../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** Files › Download from a link: paste a link and its file is saved into the folder that is open.
 *  This computer downloads it and sends it on to the PS4 as it arrives (an upload in Tasks, which
 *  resumes like any other); nothing is installed and nothing is kept on this computer. */
export function LinkToFolderDialog({
  addr,
  dir,
  onClose,
  onStarted,
}: {
  addr: string;
  /** The folder that was open when the action was chosen. */
  dir: string;
  onClose: () => void;
  onStarted: (name: string) => void;
}) {
  const tr = useTr();
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const link = url.trim();
  const name = isWebLink(link) ? linkSaveName(link) : null;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!isWebLink(link)) {
      setError(tr("install_link_bad"));
      return;
    }
    if (!name) {
      setError(tr("fs_link_no_name"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const id = await createTransfer(addr, link, dir);
      followTransfers(useActivity.getState().start("upload", name, { addr, detail: dir }), [id]);
      logAction(`download from a link into ${dir}: ${name}`);
      onStarted(name);
    } catch (err) {
      setError(errorText(tr, err));
      setBusy(false);
    }
  };

  return (
    <Dialog title={tr("fs_link_download")} titleIcon={<Link2 className="h-4 w-4" aria-hidden />} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate data-testid="fs-link-download">
        <p className="break-all text-sm text-[var(--color-muted)]">
          {tr("fs_link_into")} <span className="font-mono" dir="ltr">{dir}</span>
        </p>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("fs_link_field")}</span>
          <input
            className={fieldClass}
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://"
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
            aria-invalid={error ? true : undefined}
            data-testid="fs-link-url"
          />
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("fs_link_hint")}</p>
        {name && (
          <p className="break-all text-sm" data-testid="fs-link-name">
            {tr("fs_link_saved_as", { name })}
          </p>
        )}
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy || !link} data-testid="fs-link-go">
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr("download")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
