import { useEffect, useMemo, useState } from "react";
import { AlertTriangle, CheckCircle2, X } from "lucide-react";
import clsx from "clsx";
import { listLocalDir, type FsEntry, type LocalEntry } from "../api/engine";
import { namesIn } from "../lib/folderNames";
import { formatBytes } from "../lib/format";
import { isPackageLink } from "../lib/install";
import { join, localBaseName } from "../lib/ps4Path";
import {
  alreadyThere,
  batchPlan,
  choicesFor,
  comesWithFirstVolume,
  drawnRows,
  kindOf,
  ROWS_STEP,
  sameNames,
  type BatchPlan,
  type BatchRow,
  type SourceChoice,
} from "../lib/uploadBatch";
import { useTr } from "../state/lang";
import { Button } from "./Button";

const CHOICE_KEY: Record<SourceChoice, string> = {
  install: "batch_pkg_install",
  copy: "batch_pkg_copy",
  unpack: "batch_archive_unpack",
  "as-is": "batch_archive_as_is",
};
const KIND_KEY = { package: "batch_kind_package", archive: "batch_kind_archive", folder: "kind_folder", file: "kind_file" } as const;

/** Where a source's own listing is: the folder above it, on this computer. */
function parentOf(path: string): string {
  const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return at <= 0 ? path.slice(0, at + 1) : path.slice(0, at);
}

/** Upload & Install with several sources: what each one is, where it goes, and what to do with
 *  it. Nothing starts until the button. */
export function BatchReview({
  addr,
  rows,
  folder,
  destination,
  onRows,
  onStart,
  onClear,
}: {
  addr: string;
  rows: BatchRow[];
  /** The folder on the PS4 the uploads go into; null when what was typed is not one. */
  folder: string | null;
  /** The field that picks it. */
  destination: React.ReactNode;
  onRows: (rows: BatchRow[]) => void;
  onStart: (plan: BatchPlan) => void;
  onClear: () => void;
}) {
  const tr = useTr();
  const plan = batchPlan(rows);
  const goesUp = plan.upload.length + plan.unpack.length;
  const same = sameNames(plan.upload);
  const found = useLocalEntries(rows);
  const [shown, setShown] = useState(ROWS_STEP);
  const drawn = drawnRows(rows, shown, same);

  // What the folder holds already, so a row can say so before anything starts.
  const [here, setHere] = useState<{ folder: string; names: ReadonlyMap<string, FsEntry["kind"]> } | null>(null);
  const look = goesUp > 0 ? folder : null;
  useEffect(() => {
    if (!look) return;
    let gone = false;
    const t = setTimeout(() => {
      namesIn(addr, look).then(
        (names) => !gone && setHere({ folder: look, names }),
        // Not known then: the upload asks before it replaces anything.
        () => !gone && setHere(null),
      );
    }, 400);
    return () => {
      gone = true;
      clearTimeout(t);
    };
  }, [addr, look]);
  const names = here && here.folder === folder ? here.names : null;

  const paths = rows.map((r) => r.path);
  const change = (path: string, to: Partial<BatchRow>) => onRows(rows.map((r) => (r.path === path ? { ...r, ...to } : r)));
  const count = plan.install.length + goesUp;
  const ready = count > 0 && (goesUp === 0 || folder !== null) && same.size === 0;

  return (
    <section className="grid gap-3" data-testid="batch-review" aria-label={tr("batch_title", { count: rows.length })}>
      <div className="surface-panel">
        <header className="flex items-center justify-between gap-2 border-b border-[var(--color-border)] px-4 py-2.5">
          <h2 className="text-sm font-semibold">{tr("batch_title", { count: rows.length })}</h2>
          <Button size="sm" variant="ghost" onClick={onClear}>
            {tr("batch_clear")}
          </Button>
        </header>
        <ul className="divide-y divide-[var(--color-border)]">
          {drawn.map((r) => {
            const name = localBaseName(r.path);
            const entry = found.get(r.path);
            const choices = choicesFor(r.path);
            const uploads = r.include && r.choice !== "install";
            const clash = same.has(r.path);
            // An unpacked archive's own name is not what lands there.
            const there = uploads && r.choice !== "unpack" && alreadyThere(r.path, names);
            const warn = clash || there;
            return (
              <li key={r.path} className="flex items-start gap-3 px-4 py-2.5 text-sm">
                <input
                  type="checkbox"
                  className="mt-1"
                  checked={r.include}
                  onChange={(e) => change(r.path, { include: e.target.checked })}
                  aria-label={tr("batch_include", { name })}
                />
                <span className="mt-0.5 shrink-0" aria-hidden>
                  {warn ? (
                    <AlertTriangle size={14} className="text-[var(--color-warn)]" />
                  ) : (
                    <CheckCircle2 size={14} className="text-[var(--color-good)]" />
                  )}
                </span>
                <div className={clsx("min-w-0 flex-1", !r.include && "opacity-60")}>
                  <div className="flex flex-wrap items-baseline gap-x-2">
                    <span className="truncate font-medium" title={r.path} dir="auto">
                      {name}
                    </span>
                    <span className="text-xs text-[var(--color-muted)]">{tr(KIND_KEY[kindOf(r.path, entry)])}</span>
                    {entry && entry.kind !== "dir" && (
                      <span className="text-xs tabular-nums text-[var(--color-muted)]">{formatBytes(entry.size)}</span>
                    )}
                  </div>
                  {uploads && folder && (
                    <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                      → {r.choice === "unpack" ? folder : join(folder, name)}
                    </p>
                  )}
                  {!r.include && comesWithFirstVolume(r.path, paths) && <p className="text-xs text-[var(--color-muted)]">{tr("batch_archive_part")}</p>}
                  {clash && <p className="text-xs text-[var(--color-warn)]">{tr("batch_same_name")}</p>}
                  {there && <p className="text-xs text-[var(--color-warn)]">{tr("batch_already_there")}</p>}
                  {choices.length > 0 && (
                    <div
                      role="radiogroup"
                      aria-label={name}
                      className="mt-1 inline-flex max-w-full overflow-hidden rounded-[var(--radius-field)] border border-[var(--color-border)] text-xs"
                    >
                      {choices.map((c) => (
                        <button
                          key={c}
                          type="button"
                          role="radio"
                          aria-checked={r.choice === c}
                          onClick={() => change(r.path, { choice: c })}
                          className={clsx(
                            "px-2 py-0.5 max-md:min-h-9",
                            r.choice === c
                              ? "bg-[var(--color-accent-solid)] text-[var(--color-accent-contrast)]"
                              : "text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]",
                          )}
                        >
                          {tr(CHOICE_KEY[c])}
                        </button>
                      ))}
                    </div>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => onRows(rows.filter((x) => x.path !== r.path))}
                  aria-label={tr("install_remove_name", { name })}
                  title={tr("remove")}
                  className="rounded-full p-1.5 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]"
                >
                  <X size={14} aria-hidden />
                </button>
              </li>
            );
          })}
        </ul>
        {drawn.length < rows.length && (
          <div className="border-t border-[var(--color-border)] px-4 py-2 text-center">
            <Button size="sm" variant="ghost" onClick={() => setShown((n) => n + ROWS_STEP)} data-testid="batch-show-more">
              {tr("batch_show_more", { count: rows.length - drawn.length })}
            </Button>
          </div>
        )}
      </div>

      {goesUp > 0 && <div className="surface-panel p-4">{destination}</div>}
      {plan.install.length > 0 && goesUp > 0 && <p className="text-xs text-[var(--color-muted)]">{tr("batch_stream_rest")}</p>}
      <div>
        <Button variant="primary" size="lg" disabled={!ready} onClick={() => onStart(plan)} data-testid="batch-start">
          {plan.install.length > 0
            ? tr("batch_stream_now", { count: plan.install.length })
            : tr("batch_upload_now", { count: goesUp })}
        </Button>
      </div>
    </section>
  );
}

/** Each source's own entry on this computer (folder or file, its size); nothing for a link, or
 *  where the folder above it cannot be read. */
function useLocalEntries(rows: readonly BatchRow[]): ReadonlyMap<string, LocalEntry> {
  const [found, setFound] = useState<ReadonlyMap<string, LocalEntry>>(new Map());
  const paths = useMemo(() => rows.map((r) => r.path).filter((p) => !isPackageLink(p) && !p.includes("://")), [rows]);
  const key = [...new Set(paths.map(parentOf))].filter(Boolean).sort().join("\n");
  useEffect(() => {
    if (!key) return;
    let gone = false;
    for (const dir of key.split("\n")) {
      listLocalDir(dir, true, { quiet: true }).then(
        ({ entries }) => {
          if (gone) return;
          setFound((was) => {
            const next = new Map(was);
            for (const e of entries) next.set(`${dir}${dir.endsWith("/") || dir.endsWith("\\") ? "" : dir.includes("\\") ? "\\" : "/"}${e.name}`, e);
            return next;
          });
        },
        () => undefined,
      );
    }
    return () => {
      gone = true;
    };
  }, [key]);
  return found;
}
