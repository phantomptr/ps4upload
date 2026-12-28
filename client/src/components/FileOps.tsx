import { useEffect, useRef, useState, type FormEvent } from "react";
import { Copy, FileArchive, FilePen, FolderInput, KeyRound, Loader2 } from "lucide-react";
import {
  TEXT_FILE_MAX,
  cancelDiskUsage,
  cancelJob,
  diskUsageStatus,
  startDiskUsage,
  chmodPath,
  copyPath,
  extractZip,
  JOB_LOOK_FAILURES,
  listJobs,
  movePath,
  writeTextFile,
  type FsEntry,
} from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { Dialog } from "./Dialog";
import { ProgressBar } from "./ProgressBar";
import { Toggle } from "./Toggle";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { destProblem, modeLetters, parseMode, textFits } from "../lib/fileOps";
import { formatBytes, percent } from "../lib/format";
import { join, validName } from "../lib/ps4Path";
import { errorWords, useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

export type FileAction = "copy" | "move" | "chmod";

/** More things to do with one file or folder: copy, move, permissions. */
export function FileActionsDialog({
  entry,
  onClose,
  onPick,
}: {
  entry: FsEntry;
  onClose: () => void;
  onPick: (a: FileAction) => void;
}) {
  const tr = useTr();
  const items: { id: FileAction; key: string; Icon: typeof Copy }[] = [
    { id: "copy", key: "fileops_copy", Icon: Copy },
    { id: "move", key: "fileops_move", Icon: FolderInput },
    { id: "chmod", key: "fileops_chmod", Icon: KeyRound },
  ];
  return (
    <Dialog title={tr("fileops_more_name", { name: entry.name })} onClose={onClose}>
      <div className="flex flex-col gap-2">
        {items.map(({ id, key, Icon }) => (
          <Button key={id} className="justify-start" onClick={() => onPick(id)}>
            <Icon className="h-4 w-4" aria-hidden />
            {tr(key)}
          </Button>
        ))}
      </div>
      <div className="mt-4 flex justify-end">
        <Button onClick={onClose}>{tr("cancel")}</Button>
      </div>
    </Dialog>
  );
}

/** A copy or move running as a job on the PS4. */
export interface FileJob {
  id: string;
  op: "copy" | "move" | "extract";
  name: string;
  /** The Activity entry following it. */
  act: string;
}

/** Copy or move one file or folder to a new path; a job starts, or a move on one drive is done. */
export function CopyMoveDialog({
  addr,
  dir,
  entry,
  op,
  onClose,
  onStarted,
  onMoved,
  places = [],
  placeName,
}: {
  addr: string;
  dir: string;
  entry: FsEntry;
  op: "copy" | "move";
  onClose: () => void;
  onStarted: (job: FileJob) => void;
  onMoved: (to: string) => void;
  /** Folders to pick from without typing (the drives, recent folders), like the sibling's Move to. */
  places?: string[];
  /** The name of the drive at a place, when it has one. */
  placeName?: (path: string) => string | undefined;
}) {
  const tr = useTr();
  const from = join(dir, entry.name);
  const [to, setTo] = useState(op === "copy" ? join(dir, tr("fileops_copy_name", { name: entry.name })) : from);
  const [overwrite, setOverwrite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const problem = destProblem(from, to);
    if (problem) {
      setError(tr(`fileops_dest_${problem}`));
      return;
    }
    const dest = to.trim();
    setBusy(true);
    setError(null);
    const { start, finish } = useActivity.getState();
    const act = start(op, entry.name, { addr, detail: dest });
    try {
      const r = op === "copy" ? await copyPath(addr, from, dest, overwrite) : await movePath(addr, from, dest, overwrite);
      logAction(`${op}: ${from} -> ${dest}${r.job ? ` (job ${r.job})` : ""}`);
      if (r.job) onStarted({ id: r.job, op, name: entry.name, act });
      else {
        finish(act, "done");
        onMoved(dest);
      }
    } catch (err) {
      finish(act, "failed", { error: errorWords(err) });
      setError(errorText(tr, err));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr(op === "copy" ? "fileops_copy_title" : "fileops_move_title", { name: entry.name })} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("fileops_new_path")}</span>
          <input
            className={`${fieldClass} font-mono`}
            value={to}
            onChange={(e) => setTo(e.target.value)}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
          />
        </label>
        {places.filter((pl) => pl !== dir).length > 0 && (
          <div className="flex flex-col gap-1.5">
            <span className="text-xs text-[var(--color-muted)]">{tr("fileops_pick_place")}</span>
            <div className="flex flex-wrap gap-1.5" data-testid="fileops-places">
              {places
                .filter((pl) => pl !== dir)
                .map((pl) => (
                  <button
                    key={pl}
                    type="button"
                    onClick={() => setTo(join(pl, entry.name))}
                    aria-pressed={to === join(pl, entry.name)}
                    className="chip min-h-8 max-w-full gap-1.5 px-3 font-mono text-xs"
                    dir="ltr"
                  >
                    <span className="truncate">{pl}</span>
                    {placeName?.(pl) && (
                      <span className="truncate font-sans text-[var(--color-muted)]" dir="auto">
                        {placeName(pl)}
                      </span>
                    )}
                  </button>
                ))}
            </div>
          </div>
        )}
        <p className="text-xs text-[var(--color-muted)]">
          {tr(op === "copy" ? "fileops_copy_hint" : "fileops_move_hint")}
        </p>
        <Toggle checked={overwrite} onChange={setOverwrite} label={tr("fileops_overwrite")} />
        {error && (
          <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr(op === "copy" ? "fileops_copy" : "fileops_move")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** One file's or folder's permissions. */
export function ChmodDialog({
  addr,
  dir,
  entry,
  onClose,
  onDone,
}: {
  addr: string;
  dir: string;
  entry: FsEntry;
  onClose: () => void;
  onDone: (mode: string) => void;
}) {
  const tr = useTr();
  const [text, setText] = useState(entry.kind === "dir" ? "755" : "644");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mode = parseMode(text);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!mode) {
      setError(tr("fileops_mode_invalid"));
      return;
    }
    const path = join(dir, entry.name);
    setBusy(true);
    setError(null);
    try {
      await chmodPath(addr, path, mode);
      logAction(`chmod ${mode}: ${path}`);
      onDone(mode);
    } catch (err) {
      setError(errorText(tr, err));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("fileops_chmod_title", { name: entry.name })} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("fileops_mode")}</span>
          <input
            className={`${fieldClass} font-mono`}
            value={text}
            onChange={(e) => setText(e.target.value)}
            inputMode="numeric"
            maxLength={4}
            autoComplete="off"
            dir="ltr"
            aria-invalid={mode ? undefined : true}
          />
        </label>
        <p className="font-mono text-xs text-[var(--color-muted)]" dir="ltr">
          {mode ? modeLetters(mode) : "—"}
        </p>
        <p className="text-xs text-[var(--color-muted)]">{tr("fileops_chmod_hint")}</p>
        {error && (
          <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy || !mode}>
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr("fileops_apply")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** A new small text file in the folder. */
export function TextFileDialog({
  addr,
  dir,
  onClose,
  onDone,
}: {
  addr: string;
  dir: string;
  onClose: () => void;
  onDone: (name: string) => void;
}) {
  const tr = useTr();
  const [name, setName] = useState("");
  const [text, setText] = useState("");
  const [overwrite, setOverwrite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const n = name.trim();
    if (!validName(n)) {
      setError(tr("name_invalid"));
      return;
    }
    if (!textFits(text, TEXT_FILE_MAX)) {
      setError(tr("fileops_text_too_big"));
      return;
    }
    const path = join(dir, n);
    setBusy(true);
    setError(null);
    try {
      await writeTextFile(addr, path, text, overwrite);
      logAction(`write: ${path} (${text.length} characters)`);
      onDone(n);
    } catch (err) {
      setError(errorText(tr, err));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("fileops_new_text")} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("name")}</span>
          <input
            className={fieldClass}
            value={name}
            onChange={(e) => setName(e.target.value)}
            maxLength={255}
            autoComplete="off"
            spellCheck={false}
            dir="auto"
          />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("fileops_text")}</span>
          <textarea
            className={`${fieldClass} min-h-40 py-2 font-mono`}
            value={text}
            onChange={(e) => setText(e.target.value)}
            spellCheck={false}
            dir="auto"
          />
        </label>
        <Toggle checked={overwrite} onChange={setOverwrite} label={tr("fileops_overwrite_file")} />
        {error && (
          <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            <FilePen className="h-4 w-4" aria-hidden />
            {tr("fileops_write")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

const POLL_MS = 700;

/** A running copy or move: its progress (asked of the helper), Stop, and how it ended. */
export function FileJobCard({
  addr,
  job,
  onEnd,
}: {
  addr: string;
  job: FileJob;
  onEnd: (outcome: "done" | "failed" | "stopped", error?: string) => void;
}) {
  const tr = useTr();
  const [progress, setProgress] = useState({ done: 0, total: 0 });
  const endRef = useRef(onEnd);
  const trRef = useRef(tr);
  useEffect(() => {
    endRef.current = onEnd;
    trRef.current = tr;
  }, [onEnd, tr]);
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    let failures = 0;
    const tick = async () => {
      try {
        const jobs = await listJobs(addr, { quiet: true });
        if (stopped) return;
        failures = 0;
        const j = jobs.find((x) => x.id === job.id);
        if (j && !["done", "failed", "cancelled"].includes(j.state)) {
          setProgress({ done: j.done, total: j.total });
          timer = setTimeout(() => void tick(), POLL_MS);
          return;
        }
        const { finish } = useActivity.getState();
        if (j?.state === "failed") {
          const cancelled = j.error === "cancelled";
          finish(job.act, cancelled ? "stopped" : "failed", cancelled ? {} : { error: j.error });
          endRef.current(cancelled ? "stopped" : "failed", j.error);
        } else if (j?.state === "cancelled") {
          finish(job.act, "stopped");
          endRef.current("stopped");
        } else if (j) {
          finish(job.act, "done");
          endRef.current("done");
        } else {
          const error = trRef.current("err_job_unknown");
          finish(job.act, "failed", { error });
          endRef.current("failed", error);
        }
      } catch (e) {
        if (stopped) return;
        // One missed answer is no end: the PS4 may only be busy with this very job.
        if (++failures < JOB_LOOK_FAILURES) {
          timer = setTimeout(() => void tick(), POLL_MS);
          return;
        }
        useActivity.getState().finish(job.act, "failed", { error: errorWords(e) });
        endRef.current("failed", errorWords(e));
      }
    };
    timer = setTimeout(() => void tick(), 200);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [addr, job.id, job.act]);
  const label = tr(
    job.op === "copy" ? "fileops_copying_name" : job.op === "move" ? "fileops_moving_name" : "unzip_running_name",
    { name: job.name },
  );
  return (
    <Card>
      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2 text-sm">
          <span className="min-w-0 truncate">{label}</span>
          <Button variant="ghost" onClick={() => void cancelJob(addr, job.id).catch(() => undefined)}>
            {tr("cancel")}
          </Button>
        </div>
        <ProgressBar label={label} value={progress.total > 0 ? percent(progress.done, progress.total) : null} />
      </div>
    </Card>
  );
}

/** Unpack a .zip on the PS4 into a folder there (named after it, next to it, by default). */
export function UnzipDialog({
  addr,
  dir,
  entry,
  onClose,
  onStarted,
}: {
  addr: string;
  dir: string;
  entry: FsEntry;
  onClose: () => void;
  onStarted: (job: FileJob) => void;
}) {
  const tr = useTr();
  const from = join(dir, entry.name);
  const [to, setTo] = useState(join(dir, entry.name.replace(/\.zip$/i, "")));
  const [overwrite, setOverwrite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const dest = to.trim();
    if (!dest.startsWith("/")) {
      setError(tr("fileops_dest_not_absolute"));
      return;
    }
    setBusy(true);
    setError(null);
    const { start, finish } = useActivity.getState();
    const act = start("unzip", entry.name, { addr, detail: dest });
    try {
      const job = await extractZip(addr, from, dest, overwrite);
      logAction(`unzip: ${from} -> ${dest} (job ${job})`);
      onStarted({ id: job, op: "extract", name: entry.name, act });
    } catch (err) {
      finish(act, "failed", { error: errorWords(err) });
      setError(errorText(tr, err));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("unzip_title", { name: entry.name })} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3" noValidate>
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("unzip_into")}</span>
          <input
            className={`${fieldClass} font-mono`}
            value={to}
            onChange={(e) => setTo(e.target.value)}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
          />
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("unzip_hint")}</p>
        <Toggle checked={overwrite} onChange={setOverwrite} label={tr("fileops_overwrite")} />
        {error && (
          <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            <FileArchive className="h-4 w-4" aria-hidden />
            {tr("unzip")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** What the sibling app's Properties shows of one entry: its name, full path (copyable), kind,
 *  size and when it changed. */
export function PropertiesDialog({
  dir,
  entry,
  lang,
  onClose,
  addr,
  known,
}: {
  dir: string;
  entry: FsEntry;
  /** A folder's size when it was measured before. */
  known?: { bytes: number; files: number; partial: boolean } | null;
  lang: string;
  onClose: () => void;
  /** The PS4: a folder's size can be measured on it. */
  addr?: string;
}) {
  const tr = useTr();
  const full = join(dir, entry.name);
  const [copied, setCopied] = useState(false);
  type Measured = { state: "idle" } | { state: "running"; files: number; bytes: number } | { state: "done"; files: number; bytes: number; partial: boolean } | { state: "failed"; text: string };
  const [measured, setSize] = useState<Measured>({ state: "idle" });
  const size: Measured = measured.state === "idle" && known ? { state: "done", files: known.files, bytes: known.bytes, partial: known.partial } : measured;
  const walk = useRef<string | null>(null);
  useEffect(
    () => () => {
      if (walk.current) void cancelDiskUsage(walk.current, { quiet: true }).catch(() => undefined);
    },
    [],
  );
  const measure = async () => {
    if (!addr) return;
    setSize({ state: "running", files: 0, bytes: 0 });
    try {
      let s = await startDiskUsage(addr, full);
      walk.current = s.id;
      while (s.state === "running") {
        setSize({ state: "running", files: s.files, bytes: s.bytes });
        await new Promise((r) => setTimeout(r, 700));
        if (walk.current !== s.id) return;
        s = await diskUsageStatus(s.id, { quiet: true });
      }
      walk.current = null;
      if (s.state === "failed") setSize({ state: "failed", text: s.error ?? "" });
      else setSize({ state: "done", files: s.files, bytes: s.bytes, partial: !!s.partial || s.skipped > 0 });
    } catch (e) {
      walk.current = null;
      setSize({ state: "failed", text: errorText(tr, e) });
    }
  };
  const kind = entry.kind === "dir" ? tr("kind_folder") : entry.kind === "link" ? tr("kind_link") : tr("kind_file");
  let changed = "—";
  if (entry.mtime > 0) {
    changed = formatDate(entry.mtime * 1000, "datetime", lang);
  }
  return (
    <Dialog title={tr("fileops_properties_title", { name: entry.name })} onClose={onClose}>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-sm" data-testid="file-properties">
        <dt className="text-[var(--color-muted)]">{tr("files_col_name")}</dt>
        <dd className="min-w-0 break-all" dir="auto">{entry.name}</dd>
        <dt className="text-[var(--color-muted)]">{tr("prop_path")}</dt>
        <dd className="flex min-w-0 items-start gap-2">
          <span className="min-w-0 break-all font-mono text-xs" dir="ltr">{full}</span>
          <button
            type="button"
            onClick={() =>
              void navigator.clipboard.writeText(full).then(
                () => setCopied(true),
                () => undefined,
              )
            }
            className="inline-flex shrink-0 items-center gap-1 text-xs text-[var(--color-accent-bright)] hover:underline"
          >
            <Copy className="h-3.5 w-3.5" aria-hidden />
            {copied ? tr("thanks_copied") : tr("thanks_copy")}
          </button>
        </dd>
        <dt className="text-[var(--color-muted)]">{tr("prop_type")}</dt>
        <dd>{kind}</dd>
        {entry.kind === "file" && (
          <>
            <dt className="text-[var(--color-muted)]">{tr("files_col_size")}</dt>
            <dd dir="ltr">{formatBytes(entry.size)}</dd>
          </>
        )}
        {entry.kind === "dir" && addr && (
          <>
            <dt className="text-[var(--color-muted)]">{tr("files_col_size")}</dt>
            <dd className="flex flex-wrap items-center gap-2" data-testid="folder-size">
              {size.state === "idle" && (
                <button type="button" onClick={() => void measure()} className="text-xs text-[var(--color-accent-bright)] hover:underline">
                  {tr("prop_measure")}
                </button>
              )}
              {size.state === "running" && (
                <span className="inline-flex items-center gap-1.5 text-xs text-[var(--color-muted)]">
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                  {tr("prop_measuring", { size: formatBytes(size.bytes), files: size.files })}
                </span>
              )}
              {size.state === "done" && (
                <span>
                  {tr("prop_size_files", { size: formatBytes(size.bytes), files: size.files })}
                  {size.partial && <span className="text-xs text-[var(--color-muted)]"> · {tr("prop_size_partial")}</span>}
                </span>
              )}
              {size.state === "failed" && <span className="error-text text-xs text-[var(--color-bad)]">{size.text}</span>}
            </dd>
          </>
        )}
        <dt className="text-[var(--color-muted)]">{tr("files_col_date")}</dt>
        <dd>{changed}</dd>
      </dl>
      <div className="mt-4 flex justify-end">
        <Button onClick={onClose}>{tr("close")}</Button>
      </div>
    </Dialog>
  );
}

