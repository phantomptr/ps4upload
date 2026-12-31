import { useCallback, useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { Loader2 } from "lucide-react";
import { addArchivePassword } from "../api/archivePasswords";
import { EngineError, checkArchive, createArchiveTransfer, type ArchiveCheck } from "../api/engine";
import { logAction } from "../lib/appLog";
import { DEFAULT_EXCLUDES, needsPassword, parseExcludes, roomFor } from "../lib/archive";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { releaseAfterTransfer } from "../lib/pickedFiles";
import { localBaseName } from "../lib/ps4Path";
import { followTransfers, useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { RememberPassword } from "./ArchivePasswords";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** An archive on this computer to extract into a PS4 folder. */
export interface ArchiveAsk {
  src: string;
  dest: string;
}

/** Starts the extracting upload; throws for the dialog to say why it did not start. The password
 *  goes to the engine only: never into the log or the history. */
export async function startArchiveUpload(
  addr: string,
  { src, dest }: ArchiveAsk,
  password: string,
  excludes: string[],
): Promise<void> {
  const id = await createArchiveTransfer(addr, src, dest, password || undefined, undefined, excludes);
  releaseAfterTransfer(id, src);
  const { start } = useActivity.getState();
  followTransfers(start("extract", localBaseName(src), { addr, detail: dest, transfers: [id] }), [id]);
  logAction(`archive upload: ${src} extracted into ${dest}`);
}

type ArchiveStep =
  | { step: "checking" }
  | { step: "password"; wrong: boolean }
  | { step: "ready"; check: ArchiveCheck }
  | { step: "error"; text: string; reason?: string };

/** The "Leave out" box starts with the usual clutter, one pattern per line. */
const DEFAULT_EXCLUDES_TEXT = DEFAULT_EXCLUDES.join("\n");

/** Extract an archive into the PS4 folder: read it first (and a .rar's password when it has
 *  one), say what will happen and whether it fits, then start. The files to leave out can be
 *  changed; "Check again" reads the archive with the new list, and Start sends that list. */
export function ArchiveDialog({
  addr,
  ask,
  onClose,
  onStart,
}: {
  addr: string;
  ask: ArchiveAsk;
  onClose: () => void;
  onStart: (password: string, excludes: string[]) => Promise<void>;
}) {
  const tr = useTr();
  const [state, setState] = useState<ArchiveStep>({ step: "checking" });
  const [password, setPassword] = useState("");
  const [remember, setRemember] = useState(false);
  const [excludesText, setExcludesText] = useState(DEFAULT_EXCLUDES_TEXT);
  /** The list the shown answer was read with: Start waits for a check of the list as typed. */
  const [checkedExcludes, setCheckedExcludes] = useState<string[]>(() => parseExcludes(DEFAULT_EXCLUDES_TEXT));
  const [busy, setBusy] = useState(false);
  const [startError, setStartError] = useState<string | null>(null);
  const name = localBaseName(ask.src);
  const excludes = parseExcludes(excludesText);
  const excludesChanged = excludes.join("\n") !== checkedExcludes.join("\n");

  const check = useCallback(
    async (pw: string, list: string[], keep = false) => {
      setState({ step: "checking" });
      setStartError(null);
      setCheckedExcludes(list);
      try {
        setState({
          step: "ready",
          check: await checkArchive(addr, ask.src, ask.dest, pw || undefined, undefined, list),
        });
        // The engine saves it unless the archive refuses it; the upload goes on either way.
        if (keep) void addArchivePassword(pw, ask.src).catch(() => undefined);
      } catch (e) {
        const reason = e instanceof EngineError ? e.reason : undefined;
        if (needsPassword(reason)) setState({ step: "password", wrong: pw !== "" });
        else setState({ step: "error", text: errorText(tr, e), reason });
      }
    },
    [addr, ask.src, ask.dest, tr],
  );

  const opened = useRef(false);
  useEffect(() => {
    // Not on the way back to a page this was left open on: what was typed and read stays.
    if (opened.current) return;
    opened.current = true;
    void check("", parseExcludes(DEFAULT_EXCLUDES_TEXT));
    // Read once when the dialog opens; the password step and "Check again" ask again themselves.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const start = async () => {
    setBusy(true);
    setStartError(null);
    try {
      await onStart(password, checkedExcludes);
    } catch (e) {
      setBusy(false);
      const reason = e instanceof EngineError ? e.reason : undefined;
      if (needsPassword(reason)) setState({ step: "password", wrong: password !== "" });
      else setStartError(errorText(tr, e));
    }
  };

  const room = state.step === "ready" ? roomFor(state.check) : null;
  const leaveOut = (
    <label className="flex flex-col gap-1">
      <span className="text-[var(--color-muted)]">{tr("archive_leave_out")}</span>
      <textarea
        className={clsx(fieldClass, "py-1.5 font-mono text-xs")}
        rows={4}
        value={excludesText}
        onChange={(e) => setExcludesText(e.target.value)}
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
      />
      <span className="text-xs text-[var(--color-muted)]">{tr("archive_leave_out_hint")}</span>
    </label>
  );
  return (
    <Dialog title={tr("archive_title", { name })} onClose={onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={ask.src}>
          {ask.src}
        </p>
        {state.step === "checking" && (
          <p className="flex items-center gap-2 text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("archive_checking")}
          </p>
        )}
        {state.step === "password" && (
          <form
            className="flex flex-col gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              if (password) void check(password, excludes, remember);
            }}
          >
            <p role={state.wrong ? "alert" : undefined} className={state.wrong ? "text-[var(--color-bad)]" : undefined}>
              {tr(state.wrong ? "err_archive_password_wrong" : "err_archive_password_required")}
            </p>
            <label className="flex flex-col gap-1">
              <span className="text-[var(--color-muted)]">{tr("archive_password")}</span>
              <input
                type="password"
                className={fieldClass}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                dir="ltr"
              />
            </label>
            <RememberPassword checked={remember} onChange={setRemember} />
            <div className="flex justify-end gap-2">
              <Button onClick={onClose}>{tr("cancel")}</Button>
              <Button type="submit" variant="primary" disabled={!password}>
                {tr("archive_continue")}
              </Button>
            </div>
          </form>
        )}
        {state.step === "error" && (
          <>
            <p role="alert" className="error-text text-[var(--color-bad)]">
              {state.text}
            </p>
            {/* Nothing left to upload: the list may be what to change. */}
            {state.reason === "archive_empty" && leaveOut}
            <div className="flex justify-end gap-2">
              <Button onClick={onClose}>{tr("close")}</Button>
              {state.reason === "archive_empty" && (
                <Button variant="primary" onClick={() => void check(password, excludes)} disabled={!excludesChanged}>
                  {tr("archive_check_again")}
                </Button>
              )}
            </div>
          </>
        )}
        {state.step === "ready" && (
          <>
            <p>
              {tr("archive_summary", { count: state.check.files, size: formatBytes(state.check.bytes) })}
            </p>
            <p>
              {tr("archive_into")}{" "}
              <span className="font-mono" dir="ltr">
                {ask.dest}
              </span>
            </p>
            <p className="text-[var(--color-muted)]">{tr("archive_replaces")}</p>
            {state.check.leftOut > 0 && (
              <p className="text-[var(--color-muted)]">{tr("archive_left_out", { count: state.check.leftOut })}</p>
            )}
            {leaveOut}
            {room === "fits" && (
              <p className="text-[var(--color-muted)]">
                {tr("archive_free", { free: formatBytes(state.check.freeBytes ?? 0) })}
              </p>
            )}
            {room === "unknown" && <p className="text-[var(--color-muted)]">{tr("archive_free_unknown")}</p>}
            {room === "no_room" && (
              <p role="alert" className="text-[var(--color-bad)]">
                {tr("archive_no_room", {
                  size: formatBytes(state.check.bytes),
                  free: formatBytes(state.check.freeBytes ?? 0),
                })}
              </p>
            )}
            {startError && (
              <p role="alert" className="error-text text-[var(--color-bad)]">
                {startError}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button onClick={onClose}>{tr("cancel")}</Button>
              {excludesChanged && (
                <Button onClick={() => void check(password, excludes)} disabled={busy}>
                  {tr("archive_check_again")}
                </Button>
              )}
              <Button
                variant="primary"
                onClick={() => void start()}
                disabled={busy || room === "no_room" || excludesChanged}
              >
                {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
                {tr("archive_start")}
              </Button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}
