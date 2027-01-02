import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link } from "react-router";
import { Download, HardDrive, PackageOpen, RotateCcw, Trash2 } from "lucide-react";
import { consolePackages, deletePath, waitForDelete, type ConsolePackage } from "../api/engine";
import { logAction } from "../lib/appLog";
import { formatBytes } from "../lib/format";
import { groupPackages, installOffer, kindKey, libraryBadge, type LibraryGroup } from "../lib/library";
import { installAllPaths, isCopy, readAutoRemove, writeAutoRemove } from "../lib/onPs4Packages";
import { track } from "../state/activity";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { Badge, type BadgeTone } from "./Badge";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";
import { EmptyState } from "./EmptyState";
import { ActionFailed, ErrorCard, type FailedAction } from "./ErrorCard";
import { FoldSection } from "./FoldSection";
import { Spinner } from "./Spinner";
import { Toggle } from "./Toggle";

const BADGE_TONE: Record<string, BadgeTone> = { good: "good", accent: "accent", muted: "neutral", warn: "warn" };

/** Upload & Install › Already on the PS4: packages on a USB drive plugged into it, and package
 *  copies put on it before. They install from where they are. Looked for when it is opened. */
export function OnPs4Packages({ addr }: { addr: string }) {
  const tr = useTr();
  const [count, setCount] = useState<number | null>(null);
  return (
    <FoldSection id="send-on-ps4" title={tr("onps4_title")} summary={count ? tr("onps4_count", { n: count }) : tr("onps4_short")}>
      <OnPs4List addr={addr} onCount={setCount} />
    </FoldSection>
  );
}

function OnPs4List({ addr, onCount }: { addr: string; onCount: (n: number) => void }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [list, setList] = useState<ConsolePackage[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [failed, setFailed] = useState<FailedAction | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [autoRemove, setAutoRemove] = useState(readAutoRemove);
  const { confirm, dialog } = useConfirm();
  const items = useInstallQueue((s) => s.items);
  const add = useInstallQueue((s) => s.add);
  // An install that ended changes what each row says (and may have deleted its copy).
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);
  const listed = useMemo(
    () =>
      new Set(
        items
          .filter((i) => i.addr === addr && i.source === "console" && i.state !== "done" && i.state !== "failed" && i.state !== "already")
          .map((i) => i.path),
      ),
    [items, addr],
  );
  const seq = useRef(0);
  const load = useCallback(async () => {
    const id = ++seq.current;
    setLoading(true);
    try {
      const found = await consolePackages(addr);
      if (id !== seq.current) return;
      setList(found);
      setError(null);
      onCount(found.length);
    } catch (e) {
      if (id === seq.current) setError(e);
    } finally {
      if (id === seq.current) setLoading(false);
    }
  }, [addr, onCount]);
  useEffect(() => {
    void load();
    // An answer that comes after this is about what was asked before.
    const asked = seq;
    return () => {
      asked.current++;
    };
  }, [load, gamesChanged]);

  const groups = useMemo(() => groupPackages(list ?? [], [], lang), [list, lang]);
  const byPath = useMemo(() => new Map((list ?? []).map((p) => [p.path, p])), [list]);
  const toInstall = useMemo(() => installAllPaths(list ?? [], listed), [list, listed]);
  const copies = (list ?? []).filter((p) => isCopy(p.path) && !listed.has(p.path));
  const copyBytes = copies.reduce((n, p) => n + p.size, 0);

  /** Asks, then deletes the packages one after another. */
  const remove = async (pkgs: ConsolePackage[]) => {
    const one = pkgs.length === 1 ? pkgs[0] : null;
    const yes = await confirm({
      title: one ? tr("delete_name", { name: one.file }) : tr("onps4_clear_title"),
      body: one ? tr("delete_file_confirm") : tr("onps4_clear_body", { n: pkgs.length }),
      details: pkgs.flatMap(filesOf),
      danger: true,
      confirmLabel: tr("delete"),
    });
    if (!yes) return;
    setDeleting(true);
    setFailed(null);
    try {
      for (const p of pkgs) {
        logAction(`delete package: ${p.path}`);
        await track("delete", p.file, { addr, detail: p.path }, async () => {
          for (const f of filesOf(p)) await waitForDelete(addr, await deletePath(addr, f), f);
        });
      }
    } catch (e) {
      // Apart from the list's own failure: reading the list again below clears that one.
      setFailed({ action: tr("delete"), error: e });
    } finally {
      setDeleting(false);
      await load();
    }
  };

  return (
    <>
      {dialog}
      <p className="text-sm text-[var(--color-muted)]">{tr("onps4_help")}</p>
      <Toggle
        checked={autoRemove}
        onChange={(on) => {
          writeAutoRemove(on);
          setAutoRemove(on);
        }}
        label={tr("onps4_auto_remove")}
      />
      <div className="flex flex-wrap items-center justify-end gap-2">
        {toInstall.length > 1 && (
          <Button size="sm" leftIcon={<Download size={14} aria-hidden />} onClick={() => add(addr, "console", toInstall)}>
            {tr("onps4_install_all")} ({toInstall.length})
          </Button>
        )}
        <Button size="sm" loading={loading} leftIcon={<RotateCcw size={13} aria-hidden />} onClick={() => void load()}>
          {tr("refresh")}
        </Button>
      </div>
      {failed && <ActionFailed failed={failed} onDismiss={() => setFailed(null)} />}
      {error !== null && <ErrorCard error={error} onRetry={() => void load()} />}
      {list === null && loading && (
        <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Spinner size={14} />
          {tr("onps4_scanning")}
        </p>
      )}
      {list !== null && list.length === 0 && <EmptyState icon={PackageOpen} body={tr("onps4_empty")} />}
      {groups.map((g) => (
        <Group
          key={g.key}
          group={g}
          packageAt={(path) => byPath.get(path)}
          listed={listed}
          busy={deleting}
          onInstall={(p) => add(addr, "console", [p.path])}
          onDelete={(p) => void remove([p])}
        />
      ))}
      {copies.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--color-border)] pt-3 text-xs text-[var(--color-muted)]">
          <span>{tr("onps4_count", { n: list?.length ?? 0 })}</span>
          <div className="flex items-center gap-2">
            <Button size="sm" loading={deleting} onClick={() => void remove(copies)}>
              {tr("onps4_clear_all")}
            </Button>
            <span className="tabular-nums">{tr("onps4_size", { size: formatBytes(copyBytes) })}</span>
          </div>
        </div>
      )}
    </>
  );
}

const SECTIONS = [
  { key: "onps4_section_game", kinds: ["game", "other"] },
  { key: "onps4_section_updates", kinds: ["update"] },
  { key: "onps4_section_dlc", kinds: ["addon"] },
] as const;

/** One game's packages: the game, its updates, its add-ons. */
function Group({
  group,
  packageAt,
  listed,
  busy,
  onInstall,
  onDelete,
}: {
  group: LibraryGroup;
  packageAt: (path: string) => ConsolePackage | undefined;
  listed: ReadonlySet<string>;
  busy: boolean;
  onInstall: (p: ConsolePackage) => void;
  onDelete: (p: ConsolePackage) => void;
}) {
  const tr = useTr();
  const pkgs = group.packages.map((p) => packageAt(p.path)).filter((p) => p !== undefined);
  return (
    <section
      data-testid="onps4-group"
      className="rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-3 shadow-[var(--edge-highlight),var(--shadow-1)]"
    >
      <div className="mb-3 border-b border-[var(--color-border)] pb-3">
        <h3 className="truncate text-sm font-semibold" dir="auto">
          {group.name}
        </h3>
        <p className="mt-0.5 flex flex-wrap items-center gap-2 text-xs text-[var(--color-muted)]">
          {group.titleId && (
            <span className="font-mono" dir="ltr">
              {group.titleId}
            </span>
          )}
          <span>{tr("onps4_count", { n: pkgs.length })}</span>
        </p>
      </div>
      <div className="grid gap-4">
        {SECTIONS.map((s) => {
          const rows = pkgs.filter((p) => (s.kinds as readonly string[]).includes(p.kind));
          if (rows.length === 0) return null;
          return (
            <div key={s.key}>
              <p className="mb-2 text-xs font-semibold uppercase tracking-wide text-[var(--color-muted)]">{tr(s.key)}</p>
              <ul className="grid gap-2">
                {rows.map((p) => (
                  <Row
                    key={p.path}
                    pkg={p}
                    inList={listed.has(p.path)}
                    busy={busy}
                    onInstall={() => onInstall(p)}
                    onDelete={() => onDelete(p)}
                  />
                ))}
              </ul>
            </div>
          );
        })}
      </div>
    </section>
  );
}

/** A package's files on the PS4: all its parts. */
const filesOf = (p: ConsolePackage): string[] => (p.parts.length > 1 ? p.parts : [p.path]);

function Row({
  pkg,
  inList,
  busy,
  onInstall,
  onDelete,
}: {
  pkg: ConsolePackage;
  inList: boolean;
  busy: boolean;
  onInstall: () => void;
  onDelete: () => void;
}) {
  const tr = useTr();
  const badge = libraryBadge(pkg, "");
  const offer = installOffer(pkg);
  const facts = [
    tr(kindKey(pkg.kind)),
    pkg.version ? tr("library_version", { version: pkg.version }) : "",
    pkg.size > 0 ? formatBytes(pkg.size) : "",
    pkg.parts.length > 1 ? tr("pkg_parts_count", { n: pkg.parts.length }) : "",
  ].filter(Boolean);
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface)] px-3 py-2">
      <div className="min-w-0 flex-[1_1_12rem]">
        <p className="truncate text-sm font-medium" dir="ltr" title={pkg.path}>
          {pkg.file}
        </p>
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-[var(--color-muted)]">
          <span className="inline-flex items-center gap-1 font-mono" dir="ltr">
            <HardDrive size={12} aria-hidden />
            {pkg.drive}
          </span>
          <span>{facts.join(" · ")}</span>
          {badge && (
            <Badge tone={BADGE_TONE[badge.tone]} variant="soft">
              {tr(badge.key, badge.params)}
            </Badge>
          )}
        </p>
        {offer === "needs_game" && <p className="text-xs text-[var(--color-muted)]">{tr("library_needs_game_hint")}</p>}
      </div>
      <div className="flex items-center gap-1">
        {inList ? (
          <span className="text-xs text-[var(--color-muted)]">{tr("library_in_list")}</span>
        ) : (
          !pkg.unread && (
            <Button
              size="sm"
              disabled={busy || offer === "needs_game"}
              aria-label={tr("library_install_name", { name: pkg.file })}
              onClick={onInstall}
            >
              {tr("library_install")}
            </Button>
          )
        )}
        <Link
          to={`/files?path=${encodeURIComponent(pkg.path.slice(0, pkg.path.lastIndexOf("/")) || "/")}`}
          className="px-2 text-xs font-medium text-[var(--color-accent-bright)] hover:underline"
        >
          {tr("open_files")}
        </Link>
        <Button
          size="sm"
          variant="ghost"
          disabled={busy || inList}
          aria-label={tr("delete_name", { name: pkg.file })}
          title={tr("delete_name", { name: pkg.file })}
          leftIcon={<Trash2 size={14} aria-hidden />}
          onClick={onDelete}
        />
      </div>
    </li>
  );
}
