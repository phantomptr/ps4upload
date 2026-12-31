/** What the Clean Up screen and a game's page both show of the leftovers (lib/useLeftovers): the
 *  look's progress, a group with its checkboxes, the question before deleting, and how it went. */
import type { ReactNode } from "react";
import { FileX, FolderX, Gamepad2, PackageX, Square, SquareCheck, type LucideIcon } from "lucide-react";
import type { CleanupItem, CleanupKind } from "../api/engine";
import { leafName, type LeftoverGroup } from "../lib/cleanup";
import { partialKey } from "../lib/diskUsage";
import { formatBytes, percent } from "../lib/format";
import { formatDate, formatNumber } from "../lib/formatDate";
import type { Leftovers } from "../lib/useLeftovers";
import { useLangStore, useTr } from "../state/lang";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorCard, OpenConnectionLink } from "./ErrorCard";
import { ProgressBar } from "./ProgressBar";

const KIND_KEYS: Record<CleanupKind, { title: string; hint: string }> = {
  package: { title: "cleanup_kind_package", hint: "cleanup_kind_package_hint" },
  partial: { title: "cleanup_kind_partial", hint: "cleanup_kind_partial_hint" },
  empty_folder: { title: "cleanup_kind_empty_folder", hint: "cleanup_kind_empty_folder_hint" },
};

const KIND_ICONS = { package: PackageX, partial: FileX, empty_folder: FolderX } as const;

/** How the look goes, and what stopped it. */
export function LeftoversProgress({ of }: { of: Leftovers }) {
  const tr = useTr();
  const { scan, running, starting, error, look } = of;
  const partial = partialKey(scan?.partial);
  return (
    <>
      {running && scan && (
        <div className="mt-3 flex flex-col gap-2 text-sm">
          <p className="text-[var(--color-muted)]">
            {tr("cleanup_looking", { dirs: formatNumber(scan.dirsScanned), files: formatNumber(scan.files) })}
          </p>
          <ProgressBar value={null} label={tr("cleanup_looking_label")} />
        </div>
      )}
      {scan?.state === "failed" && scan.error && (
        <div className="mt-3">
          <ErrorCard
            title={tr("err_request_failed")}
            detail={tr("err_details", { details: scan.error })}
            onRetry={() => void look()}
            retrying={starting}
          />
        </div>
      )}
      {partial && <p className="mt-3 text-sm text-[var(--color-warn)]">{tr(partial)}</p>}
      {error && (
        <div className="mt-3">
          <ErrorCard
            error={error.error}
            onRetry={running ? undefined : () => void look()}
            retrying={starting}
            action={error.connection ? <OpenConnectionLink /> : undefined}
          />
        </div>
      )}
    </>
  );
}

/** How the deletion goes, or went. */
export function RemovalStatus({ of }: { of: Leftovers }) {
  const tr = useTr();
  const { removal, dismissRemoval } = of;
  if (!removal) return null;
  return (
    <div className="flex flex-col gap-2 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="font-medium">
          {removal.finished
            ? tr("cleanup_removed", { n: removal.done, size: formatBytes(removal.bytes) })
            : tr("cleanup_removing", { done: removal.done, total: removal.total })}
        </p>
        {removal.finished && (
          <Button variant="ghost" onClick={dismissRemoval}>
            {tr("dismiss")}
          </Button>
        )}
      </div>
      {removal.error ? (
        <p role="alert" className="error-text text-[var(--color-bad)]">
          {removal.error}
        </p>
      ) : (
        <ProgressBar
          label={tr("captures_progress")}
          value={removal.finished ? 100 : percent(removal.done, removal.total)}
          tone={removal.finished ? "good" : "accent"}
        />
      )}
    </div>
  );
}

/** Leftovers of one kind: its name and what to know before deleting them. */
export function KindSection({ kind, ...rest }: { kind: CleanupKind; items: CleanupItem[]; bytes: number; of: Leftovers }) {
  const tr = useTr();
  return <Section icon={KIND_ICONS[kind]} title={tr(KIND_KEYS[kind].title)} hint={tr(KIND_KEYS[kind].hint)} sized={kind !== "empty_folder"} {...rest} />;
}

/** Leftovers of one game, or those of no game for certain. */
export function GameSection({ group, name, of }: { group: LeftoverGroup; name?: string; of: Leftovers }) {
  const tr = useTr();
  const { titleId } = group;
  return (
    <Section
      icon={Gamepad2}
      title={titleId ? (name ?? titleId) : tr("cleanup_group_other")}
      hint={titleId && name ? <span dir="ltr">{titleId}</span> : null}
      sized
      kinds
      items={group.items}
      bytes={group.bytes}
      of={of}
    />
  );
}

function Section({
  icon: Icon,
  title,
  hint,
  sized,
  kinds = false,
  items,
  bytes,
  of,
}: {
  icon: LucideIcon;
  title: string;
  hint: ReactNode;
  /** Their size is worth saying (empty folders have none). */
  sized: boolean;
  /** Each row says what kind it is. */
  kinds?: boolean;
  items: CleanupItem[];
  bytes: number;
  of: Leftovers;
}) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const { picked, removing, toggle, toggleGroup } = of;
  const all = items.every((i) => picked.has(i.path));
  return (
    <section className="surface-panel overflow-hidden" aria-label={title}>
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--color-border)] p-3 sm:p-4">
        <div className="min-w-0">
          <h2 className="flex items-center gap-2 text-base font-semibold">
            <Icon className="h-4 w-4" aria-hidden />
            <span dir="auto">{title}</span>
            <span className="text-sm font-normal text-[var(--color-muted)]">
              {sized ? `${formatNumber(items.length)} · ${formatBytes(bytes)}` : formatNumber(items.length)}
            </span>
          </h2>
          {hint && <p className="mt-0.5 text-xs text-[var(--color-muted)]">{hint}</p>}
        </div>
        <Button variant="ghost" disabled={removing} onClick={() => toggleGroup(items, !all)}>
          {all ? <SquareCheck className="h-4 w-4" aria-hidden /> : <Square className="h-4 w-4" aria-hidden />}
          {tr(all ? "captures_select_none" : "captures_select_all")}
        </Button>
      </header>
      <ul className="divide-y divide-[var(--color-border)]">
        {items.map((i) => (
          <li key={i.path}>
            <label className="flex cursor-pointer items-center gap-3 px-3 py-2 sm:px-4">
              <input
                type="checkbox"
                className="h-4 w-4 shrink-0 accent-[var(--color-accent)]"
                checked={picked.has(i.path)}
                disabled={removing}
                onChange={() => toggle(i.path)}
              />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium" dir="auto">
                  {leafName(i.path)}
                </span>
                <span className="block truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                  {i.path}
                </span>
                {kinds && (
                  <span className="block text-xs text-[var(--color-muted)]" title={tr(KIND_KEYS[i.kind].hint)}>
                    {tr(KIND_KEYS[i.kind].title)}
                  </span>
                )}
              </span>
              <span className="shrink-0 text-end text-sm tabular-nums">
                {i.kind !== "empty_folder" && formatBytes(i.size)}
                <span className="block text-xs text-[var(--color-muted)]">{i.mtime ? formatDate(i.mtime * 1000, "date", lang) : ""}</span>
              </span>
            </label>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The question before deleting: every file or folder by its path and size. */
export function LeftoversQuestion({ items, onClose, onYes }: { items: CleanupItem[]; onClose: () => void; onYes: () => void }) {
  const tr = useTr();
  const bytes = items.reduce((n, i) => n + i.size, 0);
  return (
    <Dialog title={tr("cleanup_confirm_title", { n: items.length })} onClose={onClose}>
      <p className="text-sm">{tr("cleanup_confirm", { n: items.length, size: formatBytes(bytes) })}</p>
      <ul className="mt-3 flex max-h-60 flex-col gap-1 overflow-y-auto text-xs" data-testid="leftovers-asked">
        {items.map((i) => (
          <li key={i.path} className="flex items-start justify-between gap-3">
            <span className="min-w-0 font-mono break-all" dir="ltr">
              {i.path}
            </span>
            <span className="shrink-0 tabular-nums text-[var(--color-muted)]">
              {i.kind === "empty_folder" ? tr(KIND_KEYS.empty_folder.title) : formatBytes(i.size)}
            </span>
          </li>
        ))}
      </ul>
      <div className="mt-4 flex justify-end gap-2">
        <Button onClick={onClose}>{tr("cancel")}</Button>
        <Button variant="danger" onClick={onYes}>
          {tr("delete")}
        </Button>
      </div>
    </Dialog>
  );
}
