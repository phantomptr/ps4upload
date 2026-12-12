// "Also keep a copy on a PS4 drive": each automatic backup is copied to the PS4's internal
// storage, a USB drive or extended storage too.

import { useEffect, useId, useState } from "react";

import { getVolumes, type ConsoleCopyStatus, type Volume } from "../../api/engine";
import { errorText } from "../../lib/errorText";
import { formatDate } from "../../lib/formatDate";
import { useTr, type Translator } from "../../state/lang";

/** The internal storage, as the engine names it for the copy. */
export const INTERNAL_DRIVE = "/data";

/** The PS4's drives a copy can go to: its internal storage (as /data, on the disk /user is on),
 *  and the USB drives and extended storage it can write to. */
export function copyDrives(volumes: readonly Volume[]): Volume[] {
  const out = volumes.filter((v) => v.writable && /^\/mnt\/(usb[0-7]|ext[01])$/.test(v.path));
  const internal = volumes.find((v) => v.path === INTERNAL_DRIVE) ?? volumes.find((v) => v.path === "/user");
  return internal ? [{ ...internal, path: INTERNAL_DRIVE }, ...out] : out;
}

/** "Internal storage (/data)", "Extended storage (/mnt/ext0)", "USB drive (/mnt/usb0)". */
export function consoleDriveLabel(path: string, tr: Translator, name?: string): string {
  if (path === INTERNAL_DRIVE) return tr("saves_auto_console_drive_internal", { path }, "Internal storage ({path})");
  const shown = name ? `${name} (${path})` : path;
  return path.startsWith("/mnt/usb")
    ? tr("saves_auto_console_drive_usb", { path: shown }, "USB drive ({path})")
    : tr("saves_auto_console_drive_ext_ps4", { path: shown }, "Extended storage ({path})");
}

/** The drive to start with when the copy is switched on: the first extended storage, else the
 *  first USB drive, else the internal storage (the one a reset of the PS4 wipes). */
export function firstConsoleDrive(drives: readonly Volume[]): string | null {
  return (
    drives.find((d) => d.path.startsWith("/mnt/ext")) ??
    drives.find((d) => d.path.startsWith("/mnt/usb")) ??
    drives[0]
  )?.path ?? null;
}

export function ConsoleCopyChoice({
  addr,
  drive,
  status,
  disabled,
  onChange,
}: {
  addr: string;
  /** The engine's setting ("" for off). */
  drive: string;
  status?: ConsoleCopyStatus;
  disabled?: boolean;
  onChange: (drive: string) => void;
}) {
  const tr = useTr();
  const id = useId();
  const [drives, setDrives] = useState<Volume[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setDrives(null);
    setError(null);
    getVolumes(addr, { quiet: true }).then(
      (v) => live && setDrives(copyDrives(v)),
      (e: unknown) => live && setError(errorText(tr, e)),
    );
    return () => {
      live = false;
    };
  }, [addr, tr]);
  const on = drive.trim() !== "";
  const first = drives ? firstConsoleDrive(drives) : null;
  const listed = drives?.some((d) => d.path === drive) ?? false;
  return (
    <div className="flex flex-col gap-1 border-t border-[var(--color-border)] pt-3" data-testid="auto-backup-console">
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          checked={on}
          disabled={disabled || (!on && !first)}
          onChange={(e) => onChange(e.target.checked ? (first ?? "") : "")}
          data-testid="auto-backup-console-toggle"
        />
        <span className="font-medium">{tr("saves_auto_console_copy_ps4", undefined, "Also keep a copy on a PS4 drive")}</span>
      </label>
      <p className="text-xs text-[var(--color-muted)]">
        {tr(
          "saves_auto_console_note_ps4",
          undefined,
          "Each new backup is also copied to ps4upload/save-backups on the PS4 drive you choose: its internal storage, a USB drive or extended storage. A reset of the PS4 wipes the internal storage, and formatting a drive wipes that drive, so the copy on a computer or a server is the safer one.",
        )}
      </p>
      {error ? (
        <p className="text-xs text-[var(--color-bad)]">{error}</p>
      ) : drives && drives.length === 0 ? (
        <p className="text-xs text-[var(--color-muted)]" data-testid="auto-backup-console-none">
          {tr("saves_auto_console_no_drive_ps4", undefined, "This PS4 has no drive to copy to.")}
        </p>
      ) : null}
      {drive === INTERNAL_DRIVE && (
        <p className="text-xs text-[var(--color-warn)]" data-testid="auto-backup-console-internal-warn">
          {tr(
            "saves_auto_console_internal_warn_ps4",
            undefined,
            "On the internal storage these copies are lost if the PS4 is reset or its storage is wiped. They help when a save goes wrong, not when the console does.",
          )}
        </p>
      )}
      {on && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <label htmlFor={id} className="text-xs text-[var(--color-muted)]">
            {tr("saves_auto_console_drive_label_ps4", undefined, "PS4 drive")}
          </label>
          <select
            id={id}
            className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
            value={drive}
            disabled={disabled}
            onChange={(e) => onChange(e.target.value)}
            data-testid="auto-backup-console-drive"
          >
            {!listed && (
              <option value={drive}>
                {drives
                  ? tr("saves_auto_console_drive_missing", { path: drive }, "{path} (not plugged in)")
                  : consoleDriveLabel(drive, tr)}
              </option>
            )}
            {(drives ?? []).map((d) => (
              <option key={d.path} value={d.path}>
                {consoleDriveLabel(d.path, tr, d.driveName)}
              </option>
            ))}
          </select>
        </div>
      )}
      {status && status.at > 0 && (
        <p className="text-xs text-[var(--color-muted)]" data-testid="auto-backup-console-status">
          {tr(
            "saves_auto_console_last_ps4",
            { when: formatDate(status.at), ok: status.copied, skipped: status.skipped, failed: status.failed },
            "Last copy to the PS4 drive ({when}): {ok} copied, {skipped} skipped, {failed} failed.",
          )}
          {status.note ? ` ${status.note}` : ""}
        </p>
      )}
    </div>
  );
}
