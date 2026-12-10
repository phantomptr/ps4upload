import { useEffect, useState } from "react";
import clsx from "clsx";
import { Loader2 } from "lucide-react";
import { getConsoleStatus, getPackageDetails, packageIconUrl, type PackageDetails } from "../api/engine";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { initials } from "../lib/games";
import { kindKey } from "../lib/library";
import { packageNotes } from "../lib/packageInfo";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";

type Loaded =
  | { state: "loading" }
  | { state: "done"; details: PackageDetails; firmware?: string }
  | { state: "failed"; err: unknown };

/** A package on this computer in detail: its icon, title, IDs, versions, type, size and the
 *  firmware it needs; with a PS4, what stands in the way of installing it there. */
export function PackageDetailsDialog({ path, addr, onClose }: { path: string; addr?: string; onClose: () => void }) {
  const tr = useTr();
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  // Retry: reads the package again.
  const [again, setAgain] = useState(0);
  useEffect(() => {
    let gone = false;
    Promise.all([
      getPackageDetails(path, addr),
      // The PS4's firmware, as its console card shows it; unknown when the helper doesn't answer.
      addr ? getConsoleStatus(addr).then((s) => s.firmware, () => undefined) : Promise.resolve(undefined),
    ]).then(
      ([details, firmware]) => {
        if (!gone) setLoaded({ state: "done", details, firmware });
      },
      (err: unknown) => {
        if (!gone) setLoaded({ state: "failed", err });
      },
    );
    return () => {
      gone = true;
    };
  }, [path, addr, again]);

  return (
    <Dialog title={tr("pkg_details_title")} onClose={onClose}>
      <div className="flex flex-col gap-3">
        {loaded.state === "loading" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("pkg_details_reading")}
          </p>
        )}
        {loaded.state === "failed" && (
          <ErrorCard
            words={tr("pkg_details_failed", { error: errorText(tr, loaded.err) })}
            onRetry={() => {
              setLoaded({ state: "loading" });
              setAgain((n) => n + 1);
            }}
          />
        )}
        {loaded.state === "done" && <DetailsBody d={loaded.details} firmware={loaded.firmware} />}
        <div className="flex justify-end">
          <Button onClick={onClose}>{tr("close")}</Button>
        </div>
      </div>
    </Dialog>
  );
}

function DetailsBody({ d, firmware }: { d: PackageDetails; firmware?: string }) {
  const tr = useTr();
  const notes = packageNotes(d, firmware);
  const rows: [string, string, boolean?][] = [
    [tr("pkg_details_kind"), d.contentType ? `${tr(kindKey(d.kind))} (${d.contentType})` : tr(kindKey(d.kind))],
    [tr("pkg_details_title_id"), d.titleId, true],
    [tr("pkg_details_content_id"), d.contentId, true],
    [tr("pkg_details_version"), d.appVer || d.version || tr("pkg_details_unknown")],
    ...(d.pkgVer && d.pkgVer !== (d.appVer || d.version)
      ? ([[tr("pkg_details_pkg_version"), d.pkgVer]] as [string, string][])
      : []),
    [tr("pkg_details_size"), formatBytes(d.size)],
    [tr("pkg_details_firmware"), d.systemVer || tr("pkg_details_firmware_any")],
    ...(firmware ? ([[tr("pkg_details_ps4_firmware"), firmware]] as [string, string][]) : []),
    ...(d.ps4 && d.installedVersion
      ? ([[tr("pkg_details_on_ps4"), tr("library_version", { version: d.installedVersion })]] as [string, string][])
      : []),
  ];
  return (
    <>
      <div className="flex items-center gap-3">
        <PackageIcon path={d.path} hasIcon={d.hasIcon} name={d.title || d.file} />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium break-words" dir="auto">
            {d.title || d.file}
          </p>
          <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={d.path}>
            {d.file}
          </p>
        </div>
      </div>
      <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
        {rows.map(([label, value, mono]) => (
          <div key={label} className="contents">
            <dt className="text-[var(--color-muted)]">{label}</dt>
            <dd className={clsx("min-w-0 break-all", mono && "font-mono text-xs leading-5")} dir={mono ? "ltr" : undefined}>
              {value}
            </dd>
          </div>
        ))}
      </dl>
      {notes.length > 0 && (
        <ul className="flex flex-col gap-1">
          {notes.map((n) => (
            <li
              key={n.key}
              role={n.tone === "warn" ? "alert" : undefined}
              className={clsx("text-sm", n.tone === "warn" ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]")}
            >
              {tr(n.key, n.params)}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

/** The icon inside the package, else the title's initials. */
export function PackageIcon({ path, hasIcon, name, size = "h-16 w-16" }: { path: string; hasIcon: boolean; name: string; size?: string }) {
  const [failed, setFailed] = useState(false);
  const box = clsx(size, "shrink-0 overflow-hidden rounded-[var(--radius-field)] bg-[var(--color-surface-3)]");
  if (!hasIcon || failed) {
    return (
      <span className={clsx(box, "flex items-center justify-center text-xs font-semibold text-[var(--color-muted)]")} aria-hidden>
        {initials(name)}
      </span>
    );
  }
  return (
    <img
      src={packageIconUrl(path)}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      className={clsx(box, "object-cover")}
    />
  );
}
