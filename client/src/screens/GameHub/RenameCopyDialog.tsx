/** Rename… on a copy: a new name where it is (its extension kept), or the name Organize gives it
 *  in one click. Rename stays off until the name is one the engine takes. */
import { useEffect, useState } from "react";
import { Loader2, PencilLine, Sparkles } from "lucide-react";
import { getCopyName, renameCopy, type CollectionCopy, type CopyNameInfo } from "../../api/collection";
import { Button, Input } from "../../components";
import { Dialog } from "../../components/Dialog";
import { logAction } from "../../lib/appLog";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";
import { nameProblem, nameProblemText, renamedFile, renameErrorText } from "./renameCopy";

export function RenameCopyDialog({
  copy,
  onClose,
  onRenamed,
}: {
  copy: CollectionCopy;
  onClose: () => void;
  /** After the rename, with the copy's new path. */
  onRenamed: (path: string) => void;
}) {
  const tr = useTr();
  const [info, setInfo] = useState<CopyNameInfo | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    getCopyName(copy.path)
      .then((i) => {
        if (!live) return;
        setInfo(i);
        setTyped(i.stem);
      })
      .catch((e: unknown) => {
        if (live) setLoadError(renameErrorText(tr, e, { name: copy.file }));
      });
    return () => {
      live = false;
    };
    // Not on `tr`: a change of language does not read the name again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [copy.path]);

  const max = info?.maxChars ?? 120;
  const file = info ? renamedFile(typed, info.extension) : "";
  const problem = info ? nameProblem(typed, max, [file]) : null;
  const problemText = typed.trim() === "" ? null : nameProblemText(tr, problem, max);
  const unchanged = !!info && typed.trim() === info.stem;
  const canonical = info?.canonical ?? null;
  const isCanonical = !!canonical && typed.trim() === canonical;

  const submit = async () => {
    if (!info || problem || unchanged || busy) return;
    setBusy(true);
    setError(null);
    try {
      const r = await renameCopy(copy.path, typed.trim());
      logAction("game: copy renamed");
      if (r.changed) pushNotice("success", tr("collection.renamed", { name: r.name }));
      onRenamed(r.path);
      onClose();
    } catch (e) {
      setError(renameErrorText(tr, e, { name: copy.file, server: info.server }));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      title={tr("collection.rename_title", { name: copy.file })}
      titleIcon={<PencilLine size={16} aria-hidden />}
      onClose={busy ? () => undefined : onClose}
      footer={
        <div className="flex flex-wrap justify-end gap-2">
          <Button size="sm" variant="secondary" onClick={onClose} disabled={busy}>
            {tr("cancel")}
          </Button>
          <Button
            size="sm"
            leftIcon={<PencilLine size={13} aria-hidden />}
            loading={busy}
            disabled={!info || !!problem || unchanged}
            data-testid="rename-copy-go"
            onClick={() => void submit()}
          >
            {tr("collection.rename_go")}
          </Button>
        </div>
      }
    >
      {!info && !loadError && (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]" role="status">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {tr("collection.rename_reading")}
        </p>
      )}
      {loadError && (
        <p className="text-sm text-[var(--color-warn)]" role="alert" data-testid="rename-copy-error">
          {loadError}
        </p>
      )}
      {info && (
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <Input
            autoFocus
            // Selected, ready to type over.
            onFocus={(e) => e.currentTarget.select()}
            label={tr(info.folder ? "collection.rename_folder_label" : "collection.rename_label")}
            labelHint={info.server ?? undefined}
            value={typed}
            onChange={(e) => {
              setTyped(e.target.value);
              setError(null);
            }}
            maxLength={max + 40}
            spellCheck={false}
            autoComplete="off"
            disabled={busy}
            dir="auto"
            data-testid="rename-copy-input"
            error={problemText ?? undefined}
            rightSlot={
              info.extension ? (
                <span className="pe-1 font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                  {info.extension}
                </span>
              ) : undefined
            }
          />
          <div className="rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-xs font-medium">{tr("collection.rename_canonical")}</span>
              <Button
                size="sm"
                variant="secondary"
                leftIcon={<Sparkles size={13} aria-hidden />}
                disabled={!canonical || isCanonical || busy}
                data-testid="rename-copy-canonical"
                onClick={() => {
                  if (!canonical) return;
                  setTyped(canonical);
                  setError(null);
                }}
              >
                {tr(isCanonical ? "collection.rename_canonical_set" : "collection.rename_canonical_use")}
              </Button>
            </div>
            <p className="mt-1 break-all font-mono text-xs text-[var(--color-muted)]" dir="auto">
              {canonical ? `${canonical}${info.extension}` : tr("collection.rename_canonical_none")}
            </p>
            <p className="mt-1 text-xs text-[var(--color-muted)]">
              {tr(info.folder ? "collection.rename_canonical_folder_hint" : "collection.rename_canonical_hint")}
            </p>
          </div>
          {error && (
            <p className="text-sm text-[var(--color-warn)]" role="alert" data-testid="rename-copy-error">
              {error}
            </p>
          )}
        </form>
      )}
    </Dialog>
  );
}
