import { useEffect, useMemo, useState } from "react";
import clsx from "clsx";
import { ArrowRight, Loader2, Undo2 } from "lucide-react";
import { Toggle } from "./Toggle";
import { renamePackages, undoRename, type RenameItem } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import {
  patternProblem,
  RENAME_PATTERNS,
  renameCounts,
  renameStateKey,
  renameStateWarns,
  toRename,
} from "../lib/pkgRename";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

type Preview =
  | { state: "idle" }
  | { state: "loading" }
  | { state: "done"; items: RenameItem[] }
  | { state: "failed"; err: unknown };

type Phase = { state: "preview" } | { state: "renaming" } | { state: "done"; items: RenameItem[]; renamed: number };

const PATTERN_KEY = "ps4upload.library.rename_pattern";

/**
 * Rename package files on this computer to a readable pattern: a choice of patterns (or one
 * typed), a preview of every new name, then Rename. A file already there is never replaced.
 * `held`: packages left out because the install list still uses them.
 */
export function RenameDialog({
  paths,
  held,
  onClose,
  onRenamed,
}: {
  paths: string[];
  held: number;
  onClose: () => void;
  onRenamed: () => void;
}) {
  const tr = useTr();
  const [saved] = useState(() => safeGetItem(PATTERN_KEY) || RENAME_PATTERNS[0]);
  const known = RENAME_PATTERNS.indexOf(saved);
  const [choice, setChoice] = useState<number | "custom">(known < 0 ? "custom" : known);
  const [custom, setCustom] = useState(saved);
  const [preview, setPreview] = useState<Preview>({ state: "idle" });
  const [skipped, setSkipped] = useState<Set<string>>(new Set());
  const [phase, setPhase] = useState<Phase>({ state: "preview" });
  const [failure, setFailure] = useState<unknown>(null);
  // Organize: each package also goes into its game's folder ("CUSA33878 - Title").
  const [folders, setFolders] = useState(false);
  const [undo, setUndo] = useState<{ state: "idle" | "busy" } | { state: "done"; undone: number }>({ state: "idle" });

  const pattern = choice === "custom" ? custom : RENAME_PATTERNS[choice];
  const problem = patternProblem(pattern);

  useEffect(() => {
    if (problem || paths.length === 0) {
      setPreview({ state: "idle" });
      return;
    }
    let gone = false;
    // A typed pattern is asked about once the typing pauses.
    const t = setTimeout(
      () => {
        setPreview({ state: "loading" });
        renamePackages(paths, pattern, false, { folders }).then(
          (r) => {
            if (!gone) setPreview({ state: "done", items: r.items });
          },
          (err: unknown) => {
            if (!gone) setPreview({ state: "failed", err });
          },
        );
      },
      choice === "custom" ? 400 : 0,
    );
    return () => {
      gone = true;
      clearTimeout(t);
    };
  }, [paths, pattern, problem, choice, folders]);

  const items = phase.state === "done" ? phase.items : preview.state === "done" ? preview.items : [];
  const send = useMemo(() => (preview.state === "done" ? toRename(preview.items, skipped) : []), [preview, skipped]);
  const counts = renameCounts(items);

  const run = async () => {
    if (send.length === 0) return;
    setPhase({ state: "renaming" });
    setFailure(null);
    // The next Rename starts with it.
    safeSetItem(PATTERN_KEY, pattern);
    try {
      const r = await renamePackages(send, pattern, true, { folders });
      logAction(`library: renamed ${r.renamed} package file(s)`);
      setPhase({ state: "done", items: r.items, renamed: r.renamed });
      onRenamed();
    } catch (e) {
      setFailure(e);
      setPhase({ state: "preview" });
    }
  };

  const undoAll = async () => {
    if (phase.state !== "done") return;
    const moves = phase.items.filter((i) => i.state === "renamed").map((i) => ({ from: i.newPath, to: i.path }));
    if (moves.length === 0) return;
    setUndo({ state: "busy" });
    setFailure(null);
    try {
      const r = await undoRename(moves);
      logAction(`library: put back ${r.undone} package file(s)`);
      setUndo({ state: "done", undone: r.undone });
      onRenamed();
    } catch (e) {
      setFailure(e);
      setUndo({ state: "idle" });
    }
  };

  const toggle = (path: string) =>
    setSkipped((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });

  return (
    <Dialog title={tr("rename_title")} onClose={onClose}>
      <div className="flex flex-col gap-3">
        <p className="text-sm text-[var(--color-muted)]">{tr("rename_intro")}</p>
        {phase.state !== "done" && (
          <>
            <Toggle
              checked={folders}
              onChange={setFolders}
              label={tr("rename_folders_label")}
              hint={tr("rename_folders_hint")}
            />
            <label className="flex flex-col gap-1 text-sm">
              <span className="text-[var(--color-muted)]">{tr("rename_pattern")}</span>
              <select
                className={fieldClass}
                value={String(choice)}
                onChange={(e) => setChoice(e.target.value === "custom" ? "custom" : Number(e.target.value))}
                disabled={phase.state === "renaming"}
              >
                {RENAME_PATTERNS.map((p, i) => (
                  <option key={p} value={String(i)}>
                    {p}
                  </option>
                ))}
                <option value="custom">{tr("rename_pattern_custom")}</option>
              </select>
            </label>
            {choice === "custom" && (
              <label className="flex flex-col gap-1 text-sm">
                <span className="text-[var(--color-muted)]">{tr("rename_pattern_words")}</span>
                <input
                  className={clsx(fieldClass, "font-mono")}
                  value={custom}
                  onChange={(e) => setCustom(e.target.value)}
                  spellCheck={false}
                  autoComplete="off"
                  dir="ltr"
                  disabled={phase.state === "renaming"}
                />
              </label>
            )}
            {problem && (
              <p role="alert" className="text-sm text-[var(--color-warn)]">
                {tr(problem)}
              </p>
            )}
          </>
        )}

        {held > 0 && phase.state !== "done" && (
          <p className="text-sm text-[var(--color-muted)]">{tr("rename_held", { count: held })}</p>
        )}
        {preview.state === "loading" && phase.state === "preview" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("rename_previewing")}
          </p>
        )}
        {preview.state === "failed" && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {tr("rename_preview_failed", { error: errorText(tr, preview.err) })}
          </p>
        )}
        {failure !== null && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {tr("rename_failed", { error: errorText(tr, failure) })}
          </p>
        )}

        {items.length > 0 && (
          <ul className="flex max-h-72 flex-col gap-2 overflow-y-auto">
            {items.map((i) => {
              const canTick = phase.state === "preview" && i.state === "rename";
              return (
                <li key={i.path} className="flex items-start gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2">
                  {canTick && (
                    <input
                      type="checkbox"
                      className="mt-1"
                      checked={!skipped.has(i.path)}
                      onChange={() => toggle(i.path)}
                      aria-label={tr("rename_keep_name", { name: i.from })}
                    />
                  )}
                  <div className="min-w-0 flex-1 text-xs">
                    <p className="break-all font-mono text-[var(--color-muted)]" dir="ltr" title={i.path}>
                      {i.from}
                    </p>
                    {i.to && i.state !== "same" && (
                      <p className="flex items-start gap-1 break-all font-mono" dir="ltr">
                        <ArrowRight className="mt-0.5 h-3 w-3 shrink-0 rtl:rotate-180" aria-hidden />
                        <span>{i.to}</span>
                      </p>
                    )}
                    <p
                      className={clsx(
                        "mt-0.5",
                        renameStateWarns(i.state) ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]",
                      )}
                    >
                      {tr(renameStateKey(i.state))}
                      {i.why && ` (${i.why})`}
                    </p>
                  </div>
                </li>
              );
            })}
          </ul>
        )}

        {phase.state === "done" ? (
          <p role="status" className="text-sm">
            {undo.state === "done" ? tr("rename_undone", { count: undo.undone }) : tr("rename_done", { count: phase.renamed })}
          </p>
        ) : (
          preview.state === "done" && (
            <p className="text-sm text-[var(--color-muted)]">
              {tr("rename_summary", { rename: counts.rename, same: counts.same, blocked: counts.blocked })}
            </p>
          )
        )}

        <div className="flex flex-wrap justify-end gap-2">
          {phase.state === "done" && phase.renamed > 0 && undo.state !== "done" && (
            <Button onClick={() => void undoAll()} disabled={undo.state === "busy"} data-testid="rename-undo">
              {undo.state === "busy" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Undo2 className="h-4 w-4" aria-hidden />}
              {tr("rename_undo")}
            </Button>
          )}
          <Button onClick={onClose}>{tr(phase.state === "done" ? "close" : "cancel")}</Button>
          {phase.state !== "done" && (
            <Button variant="primary" onClick={() => void run()} disabled={send.length === 0 || phase.state === "renaming"}>
              {phase.state === "renaming" && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
              {tr("rename_go", { count: send.length })}
            </Button>
          )}
        </div>
      </div>
    </Dialog>
  );
}
