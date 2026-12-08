import { HardDrive, Usb } from "lucide-react";
import type { Volume } from "../api/engine";
import { driveRows, type DriveRow } from "../lib/drives";
import { formatBytes } from "../lib/format";
import { useTr, type Translator } from "../state/lang";
import { ProgressBar } from "./ProgressBar";

export function driveLabel(tr: Translator, r: DriveRow): string {
  if (r.kind === "usb") return tr("storage_usb", { n: String(r.n) });
  if (r.kind === "extended") return tr("storage_extended", { n: String(r.n) });
  return tr("storage_internal");
}

/** Free space on each of the PS4's drives, with a bar of how full it is. */
export function DriveSpace({ volumes }: { volumes: Volume[] }) {
  const tr = useTr();
  const rows = driveRows(volumes);
  if (rows.length === 0) return <p className="text-sm text-[var(--color-muted)]">{tr("drives_none")}</p>;
  return (
    <ul className="flex flex-col gap-3" aria-label={tr("storage")}>
      {rows.map((r) => {
        const Icon = r.kind === "usb" ? Usb : HardDrive;
        const label = driveLabel(tr, r);
        return (
          <li key={r.path} className="flex flex-col gap-1.5">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-sm">
              <Icon className="h-4 w-4 text-[var(--color-muted)]" aria-hidden />
              <span className="font-medium">{label}</span>
              <span className="text-[var(--color-muted)]" dir="ltr">
                {tr("free_space", { free: formatBytes(r.free), total: formatBytes(r.total) })}
              </span>
            </div>
            <ProgressBar
              label={tr("drive_used", { name: label, pct: r.usedPct })}
              value={r.usedPct}
              tone={r.usedPct >= 90 ? "bad" : "accent"}
            />
          </li>
        );
      })}
    </ul>
  );
}
