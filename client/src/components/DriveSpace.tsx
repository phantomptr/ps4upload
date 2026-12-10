import { Eject, HardDrive, Usb } from "lucide-react";
import type { Volume } from "../api/engine";
import { NEARLY_FULL_PCT, driveRows, type DriveRow } from "../lib/drives";
import { formatBytes } from "../lib/format";
import { useTr, type Translator } from "../state/lang";
import { Button } from "./Button";
import { ProgressBar } from "./ProgressBar";

export function driveLabel(tr: Translator, r: DriveRow): string {
  if (r.name) return `${r.name} (${r.path})`;
  if (r.kind === "usb") return tr("storage_usb", { n: String(r.n) });
  if (r.kind === "extended") return tr("storage_extended", { n: String(r.n) });
  return tr("storage_internal");
}

/** Free space on each of the PS4's drives, with a bar of how full it is; with `onEject`, an Eject
 *  button on each USB drive. */
export function DriveSpace({
  volumes,
  onEject,
}: {
  volumes: Volume[];
  onEject?: (path: string, label: string) => void;
}) {
  const tr = useTr();
  const rows = driveRows(volumes);
  if (rows.length === 0) return <p className="text-sm text-[var(--color-muted)]">{tr("drives_none")}</p>;
  return (
    <ul className="flex flex-col gap-3" aria-label={tr("storage")}>
      {rows.map((r) => {
        const Icon = r.kind === "usb" ? Usb : HardDrive;
        const label = driveLabel(tr, r);
        // Internal storage's parts are the PS4's own business.
        const part = r.kind === "internal" ? "" : [r.path, r.fs, r.device].filter(Boolean).join(" · ");
        return (
          <li key={r.path} className="flex flex-col gap-1.5">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-sm">
              <Icon className="h-4 w-4 text-[var(--color-muted)]" aria-hidden />
              <span className="font-medium">{label}</span>
              <span className="text-[var(--color-muted)]" dir="ltr">
                {tr("free_space", { free: formatBytes(r.free), total: formatBytes(r.total) })}
              </span>
              {onEject && r.kind === "usb" && /^\/mnt\/usb[0-7]$/.test(r.path) && (
                <Button
                  variant="ghost"
                  className="ms-auto min-h-7 px-2 py-0.5 text-xs"
                  onClick={() => onEject(r.path, label)}
                  aria-label={tr("usb_eject_name", { name: label })}
                >
                  <Eject className="h-3.5 w-3.5" aria-hidden />
                  {tr("usb_eject")}
                </Button>
              )}
            </div>
            {part && (
              <span className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" data-testid="drive-part">
                {part}
              </span>
            )}
            <ProgressBar
              label={tr("drive_used", { name: label, pct: r.usedPct })}
              value={r.usedPct}
              tone={r.usedPct >= NEARLY_FULL_PCT ? "bad" : "accent"}
            />
          </li>
        );
      })}
    </ul>
  );
}
