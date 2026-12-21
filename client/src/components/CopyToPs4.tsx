/**
 * Files › Copy to another PS4: the files picked on this PS4 go into a folder of another saved
 * PS4, through this computer. First the other PS4 and the folder, then what would be copied, what
 * is there already and whether it fits, with the other PS4 named; only then does it start. Each
 * item is a transfer, so Activity & Logs shows it like an upload. Not tested on a PS4 yet.
 */
import { useEffect, useRef, useState, type FormEvent } from "react";
import { checkCopyTo, startCopyTo, type CopyToCheck, type FsEntry } from "../api/engine";
import { logAction } from "../lib/appLog";
import { copySummary } from "../lib/copyToPs4";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { join } from "../lib/ps4Path";
import { errorWords, followTransfers, useActivity } from "../state/activity";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Toggle } from "./Toggle";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

export function CopyToPs4Dialog({
  addr,
  dir,
  entries,
  others,
  onClose,
  onStarted,
}: {
  addr: string;
  /** The folder they are in. */
  dir: string;
  entries: readonly FsEntry[];
  /** The other saved PS4s (at least one). */
  others: readonly SavedConsole[];
  onClose: () => void;
  /** Called with the other PS4's name once the copies are in line. */
  onStarted: (name: string) => void;
}) {
  const tr = useTr();
  const [to, setTo] = useState(others[0].addr);
  const [dest, setDest] = useState(dir);
  const [checks, setChecks] = useState<CopyToCheck[] | null>(null);
  const [replace, setReplace] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Closing the dialog stops the look at the two PS4s.
  const stop = useRef<AbortController | null>(null);
  useEffect(() => () => stop.current?.abort(), []);

  const target = others.find((o) => o.addr === to) ?? others[0];
  const name = target.name || target.addr;
  const changed = () => {
    stop.current?.abort();
    setChecks(null);
    setReplace(false);
    setError(null);
    setBusy(false);
  };

  const look = async () => {
    const ctl = new AbortController();
    stop.current = ctl;
    setBusy(true);
    setError(null);
    try {
      const out: CopyToCheck[] = [];
      for (const e of entries) {
        out.push(await checkCopyTo(addr, join(dir, e.name), target.addr, dest.trim(), ctl.signal));
      }
      if (!ctl.signal.aborted) setChecks(out);
    } catch (e) {
      if (!ctl.signal.aborted) setError(errorText(tr, e));
    } finally {
      // A newer look has its own.
      if (stop.current === ctl) setBusy(false);
    }
  };

  const start = async () => {
    if (!checks) return;
    setBusy(true);
    setError(null);
    const { start: begin, finish } = useActivity.getState();
    let failed: unknown = null;
    let started = 0;
    for (const [i, e] of entries.entries()) {
      const act = begin("copy_to_ps4", e.name, { addr: target.addr, fromAddr: addr, detail: checks[i].target });
      try {
        const id = await startCopyTo(addr, join(dir, e.name), target.addr, dest.trim(), replace && checks[i].exists);
        followTransfers(act, [id]);
        started++;
      } catch (err) {
        finish(act, "failed", { error: errorWords(err) });
        failed ??= err;
      }
    }
    logAction(`copy: ${started}/${entries.length} item(s) from ${addr} to ${target.addr} ${dest.trim()}`);
    if (failed === null) return onStarted(name);
    // What did start goes on in Activity; look again before another try.
    setChecks(null);
    setBusy(false);
    setError(errorText(tr, failed));
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    void (checks ? start() : look());
  };

  const sum = checks && copySummary(checks);
  const ready = !sum || (!sum.blocked && sum.fits && (sum.existing.length === 0 || replace));
  return (
    <Dialog
      title={
        entries.length === 1
          ? tr("copyto_title", { name: entries[0].name })
          : tr("copyto_title_count", { count: entries.length })
      }
      onClose={onClose}
    >
      <form onSubmit={submit} className="flex flex-col gap-3 text-sm" noValidate data-testid="copy-to-ps4">
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("saves_copy_to")}</span>
          <select
            className={fieldClass}
            value={target.addr}
            onChange={(e) => {
              setTo(e.target.value);
              changed();
            }}
          >
            {others.map((o) => (
              <option key={o.addr} value={o.addr}>
                {o.name ? `${o.name} (${o.addr})` : o.addr}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("copyto_folder")}</span>
          <input
            className={`${fieldClass} font-mono`}
            value={dest}
            onChange={(e) => {
              setDest(e.target.value);
              changed();
            }}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
          />
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("copyto_hint")}</p>
        {busy && !checks && (
          <p role="status" className="text-xs text-[var(--color-muted)]">
            {tr("copyto_checking")}
          </p>
        )}
        {sum && (
          <div className="flex flex-col gap-2 border-t border-[var(--color-border)] pt-3" data-testid="copy-to-ps4-summary">
            <p className="font-medium">
              {tr("copyto_confirm", { files: sum.files, size: formatBytes(sum.bytes), name, addr: target.addr, folder: dest.trim() })}
            </p>
            {sum.links > 0 && <p className="text-xs text-[var(--color-muted)]">{tr("copyto_links", { count: sum.links })}</p>}
            {sum.blocked ? (
              <p role="alert" className="text-[var(--color-bad)]">
                {tr("copyto_blocked", { name })}
              </p>
            ) : !sum.fits ? (
              <p role="alert" className="text-[var(--color-bad)]">
                {tr("copyto_no_room", { name, size: formatBytes(sum.bytes), free: formatBytes(sum.free) })}
              </p>
            ) : (
              sum.existing.length > 0 && (
                <>
                  <p className="text-[var(--color-warn)]">{tr("copyto_exists", { name })}</p>
                  <ul className="max-h-32 overflow-y-auto font-mono text-xs" dir="ltr">
                    {sum.existing.map((p) => (
                      <li key={p} className="truncate">
                        {p}
                      </li>
                    ))}
                  </ul>
                  <Toggle checked={replace} onChange={setReplace} label={tr("copyto_replace")} />
                </>
              )
            )}
          </div>
        )}
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" onClick={onClose}>
            {tr("cancel")}
          </Button>
          <Button type="submit" variant="primary" loading={busy} disabled={busy || !ready || !dest.trim().startsWith("/")}>
            {checks ? tr("copyto_go", { name }) : tr("copyto_check")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
