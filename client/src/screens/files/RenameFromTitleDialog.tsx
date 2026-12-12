import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import clsx from "clsx";
import { Loader2 } from "lucide-react";
import { consolePackageNames, type ConsolePackageNames } from "../../api/engine";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { errorText } from "../../lib/errorText";
import { patternProblem, RENAME_PATTERNS } from "../../lib/pkgRename";
import { safeGetItem, safeSetItem } from "../../lib/safeStorage";
import { useTr } from "../../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

const OWN_KEY = "ps4upload.files.rename_pattern";

/** The names to offer: each pattern's once, the own pattern's first, never the name it has. */
export function nameChoices(names: ConsolePackageNames["names"], current: string): string[] {
  const out: string[] = [];
  for (const n of names) if (n.name && n.name !== current && !out.includes(n.name)) out.push(n.name);
  return out;
}

/**
 * Files › Rename from title: a package on the PS4 named from what it says about itself (its
 * title, title ID, version and kind), by the patterns Games' Rename offers or one typed here. Only
 * the file's name changes, in the same folder.
 */
export function RenameFromTitleDialog({
  addr,
  path,
  name,
  onClose,
  onRename,
}: {
  addr: string;
  /** The package's full path on the PS4. */
  path: string;
  /** Its name now. */
  name: string;
  onClose: () => void;
  /** Renames it; a failure is shown in the dialog. */
  onRename: (newName: string) => Promise<void>;
}) {
  const tr = useTr();
  const [own, setOwn] = useState(() => safeGetItem(OWN_KEY) ?? "");
  const ownProblem = own.trim() ? patternProblem(own) : null;
  const [read, setRead] = useState<{ state: "loading" } | { state: "done"; r: ConsolePackageNames } | { state: "failed"; err: unknown }>({
    state: "loading",
  });
  const [draft, setDraft] = useState(name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const patterns = useMemo(
    () => (own.trim() && !ownProblem ? [own.trim(), ...RENAME_PATTERNS.filter((p) => p !== own.trim())] : [...RENAME_PATTERNS]),
    [own, ownProblem],
  );

  const first = useRef(true);
  useEffect(() => {
    let gone = false;
    // A typed pattern is asked about once the typing pauses.
    const t = setTimeout(
      () => {
        consolePackageNames(addr, path, patterns).then(
          (r) => !gone && setRead({ state: "done", r }),
          (err: unknown) => !gone && setRead({ state: "failed", err }),
        );
      },
      first.current ? 0 : 400,
    );
    first.current = false;
    return () => {
      gone = true;
      clearTimeout(t);
    };
  }, [addr, path, patterns]);

  const choices = read.state === "done" ? nameChoices(read.r.names, name) : [];

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const n = draft.trim();
    if (!n || n.includes("/")) {
      setError(tr("name_invalid"));
      return;
    }
    if (n === name) {
      onClose();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onRename(n);
    } catch (err) {
      setError(errorText(tr, err));
      setBusy(false);
    }
  };

  return (
    <Dialog title={tr("fs_rename_from_title")} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate data-testid="rename-from-title">
        <p className="text-sm text-[var(--color-muted)]">{tr("fs_rename_from_title_intro")}</p>
        {read.state === "loading" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("fs_rename_reading")}
          </p>
        )}
        {read.state === "failed" && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {tr("rename_preview_failed", { error: errorText(tr, read.err) })}
          </p>
        )}
        {read.state === "done" && !read.r.title && !read.r.titleId && (
          <p className="text-sm text-[var(--color-muted)]">{tr("fs_rename_no_title")}</p>
        )}
        {choices.length > 0 && (
          <div className="flex flex-col gap-1" data-testid="rename-title-choices">
            {choices.map((c) => (
              <button
                key={c}
                type="button"
                aria-pressed={draft === c}
                onClick={() => setDraft(c)}
                className={clsx(
                  "block w-full break-all rounded-[var(--radius-field)] border px-3 py-1.5 text-start font-mono text-xs",
                  draft === c ? "border-[var(--color-accent)] bg-[var(--color-surface-2)]" : "border-[var(--color-border)]",
                )}
                dir="auto"
              >
                {c}
              </button>
            ))}
          </div>
        )}
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("fs_rename_own")}</span>
          <input
            className={clsx(fieldClass, "font-mono")}
            value={own}
            placeholder={RENAME_PATTERNS[0]}
            onChange={(e) => {
              setOwn(e.target.value);
              safeSetItem(OWN_KEY, e.target.value);
            }}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
            data-testid="rename-title-pattern"
          />
          <span className={clsx("text-xs", ownProblem ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]")}>
            {ownProblem ? tr(ownProblem) : tr("rename_pattern_words")}
          </span>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("name")}</span>
          <input
            className={fieldClass}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            maxLength={255}
            autoComplete="off"
            spellCheck={false}
            dir="auto"
            data-testid="rename-title-input"
          />
        </label>
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy || !draft.trim() || draft.trim() === name} data-testid="rename-title-ok">
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr("rename")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
