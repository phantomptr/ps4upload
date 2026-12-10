import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router";
import clsx from "clsx";
import { FolderPlus, Info, PackageCheck, PackageSearch, PencilLine, RefreshCw, Search, X } from "lucide-react";
import { gameIconUrl, listGames, scanLibrary, type Game, type LibraryPackage, type LibraryScan } from "../api/engine";
import { BrowseEngine } from "../components/BrowseEngine";
import { Button, EmptyState, ErrorCard, Spinner } from "../components";
import { Card } from "../components/Card";
import { Dialog } from "../components/Dialog";
import { PackageDetailsDialog, PackageIcon } from "../components/PackageDetailsDialog";
import { PreflightDialog } from "../components/PreflightDialog";
import { RenameDialog } from "../components/RenameDialog";
import { ConsoleLine } from "../components/NeedConsole";
import { logAction } from "../lib/appLog";
import { isDesktopApp, pickFolder } from "../lib/desktop";
import { withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { initials } from "../lib/games";
import { isBusy } from "../lib/install";
import { packageLinkFor } from "../lib/packageBuild";
import {
  bulkTargets,
  filterGroups,
  groupPackages,
  installOffer,
  kindKey,
  libraryBadge,
  mergeScans,
  parseFolders,
  uniqueFolders,
  type BadgeTone,
  type LibraryFilter,
  type LibraryGroup,
} from "../lib/library";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { SHARED_EVENT } from "../state/sharedPrefs";

const FOLDERS_KEY = "ps4upload.library.folders";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

const linkClass = "font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline";

type ScanState =
  | { state: "idle" }
  | { state: "scanning" }
  /** `again`: a new scan is on its way; the last one stays shown meanwhile. */
  | { state: "done"; scans: LibraryScan[]; errors: { folder: string; err: unknown }[]; again?: boolean };

/** What the confirmation dialog would add. */
interface BulkAsk {
  which: "newer" | "missing";
  paths: string[];
  size: number;
}

/** The Library: the Games screen's third tab (screens/GamesScreen.tsx). */
export default function Library() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="flex flex-col gap-4">
      {ps4 ? (
        <ConsoleLine name={ps4.name} addr={ps4.addr} />
      ) : (
        <p className="text-sm text-[var(--color-muted)]">
          {tr("library_no_ps4")}{" "}
          <Link to="/connection" className={linkClass}>
            {tr("open_connection")}
          </Link>
        </p>
      )}
      <LibraryView addr={ps4?.addr} />
    </div>
  );
}

function LibraryView({ addr }: { addr?: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const desktop = isDesktopApp();
  const [folders, setFolders] = useState<string[]>(() => parseFolders(safeGetItem(FOLDERS_KEY)));
  const [scan, setScan] = useState<ScanState>({ state: "idle" });
  const [games, setGames] = useState<Game[]>([]);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<LibraryFilter>("all");
  const [notice, setNotice] = useState("");
  const [added, setAdded] = useState(0);
  const [ask, setAsk] = useState<BulkAsk | null>(null);
  /** The package whose details are open. */
  const [details, setDetails] = useState<string | null>(null);
  /** Packages waiting for their checks before they go on the install list. */
  const [pending, setPending] = useState<string[] | null>(null);
  /** The packages the rename dialog works on, and how many were left out (in the install list). */
  const [renaming, setRenaming] = useState<{ paths: string[]; held: number } | null>(null);
  const items = useInstallQueue((s) => s.items);
  const add = useInstallQueue((s) => s.add);
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);
  // A newer scan wins over an older one still on its way.
  const seq = useRef(0);

  // This screen is kept while others are used: a folder added meanwhile (Network sources, another
  // browser of the same engine) is on the list when it is shown again.
  useEffect(() => {
    const read = () =>
      setFolders((was) => {
        const now = parseFolders(safeGetItem(FOLDERS_KEY));
        return now.join("\n") === was.join("\n") ? was : now;
      });
    read();
    window.addEventListener(SHARED_EVENT, read);
    return () => window.removeEventListener(SHARED_EVENT, read);
  }, []);

  const saveFolders = (next: string[]) => {
    const list = uniqueFolders(next);
    setFolders(list);
    safeSetItem(FOLDERS_KEY, JSON.stringify(list));
  };

  const run = useCallback(async () => {
    const mine = ++seq.current;
    if (folders.length === 0) {
      setScan({ state: "idle" });
      return;
    }
    setScan((prev) => (prev.state === "done" ? { ...prev, again: true } : { state: "scanning" }));
    const scans: LibraryScan[] = [];
    const errors: { folder: string; err: unknown }[] = [];
    const [, list] = await Promise.all([
      (async () => {
        for (const folder of folders) {
          try {
            scans.push(await scanLibrary(folder, addr));
          } catch (e) {
            errors.push({ folder, err: e });
          }
        }
      })(),
      addr ? listGames(addr).catch(() => [] as Game[]) : Promise.resolve([] as Game[]),
    ]);
    if (seq.current !== mine) return;
    setGames(list);
    setScan({ state: "done", scans, errors });
  }, [folders, addr]);

  useEffect(() => {
    void run();
    // gamesChanged: an install finished, so the PS4's side changed.
  }, [run, gamesChanged]);

  const merged = useMemo(() => mergeScans(scan.state === "done" ? scan.scans : []), [scan]);
  const compared = !!addr && scan.state === "done" && scan.scans.some((s) => s.ps4);
  const groups = useMemo(() => groupPackages(merged.packages, games, lang), [merged, games, lang]);
  const searched = useMemo(() => filterGroups(groups, query, "all"), [groups, query]);
  const shown = useMemo(
    () => filterGroups(groups, query, compared ? filter : "all"),
    [groups, query, filter, compared],
  );

  /** The packages already waiting or installing for this PS4. */
  const active = useMemo(
    () => new Set(items.filter((i) => i.addr === addr && (i.state === "waiting" || isBusy(i))).map((i) => i.path)),
    [items, addr],
  );

  const enqueue = (paths: string[]) => {
    if (!addr) return;
    const fresh = paths.filter((p) => !active.has(p));
    if (fresh.length === 0) return;
    // Checked against the PS4 first (space, firmware, what it has); added once that's done.
    setPending(fresh);
  };

  const addChecked = (paths: string[]) => {
    if (!addr || paths.length === 0) return;
    add(addr, "computer", paths);
    logAction(`library: ${paths.length} package(s) to the install list`);
    setAdded(paths.length);
  };

  /** Rename the packages the search and filter show, except the ones the install list still
   *  needs under their name (for any PS4). */
  const askRename = () => {
    const listed = new Set(
      items.filter((i) => i.source === "computer" && (i.state === "waiting" || isBusy(i))).map((i) => i.path),
    );
    const all = shown.flatMap((g) => g.packages.map((p) => p.path));
    const paths = all.filter((p) => !listed.has(p));
    setRenaming({ paths, held: all.length - paths.length });
  };

  const askBulk = (which: "newer" | "missing") => {
    const t = bulkTargets(searched, which);
    const paths = t.paths.filter((p) => !active.has(p));
    const take = new Set(paths);
    const size = merged.packages.filter((p) => take.has(p.path)).reduce((n, p) => n + p.size, 0);
    if (paths.length) setAsk({ which, paths, size });
  };

  const pick = async () => {
    try {
      const picked = await pickFolder(tr("library_pick_folder"));
      if (picked.length) saveFolders([...folders, ...picked]);
    } catch (e) {
      setNotice(withDetails(tr, "dialog_failed", e));
    }
  };

  const newerCount = compared ? bulkTargets(searched, "newer").paths.filter((p) => !active.has(p)).length : 0;
  const missingCount = compared ? bulkTargets(searched, "missing").paths.filter((p) => !active.has(p)).length : 0;
  const scanning = scan.state === "scanning" || (scan.state === "done" && !!scan.again);

  return (
    <div className="flex flex-col gap-4">
      <Card
        title={tr("library_folders_title")}
        actions={
          folders.length > 0 && (
            <Button onClick={() => void run()} loading={scanning} leftIcon={<RefreshCw className="h-4 w-4" aria-hidden />}>
              {tr("library_scan_again")}
            </Button>
          )
        }
      >
        <div className="flex flex-col gap-3">
          {folders.length > 0 ? (
            <ul className="flex flex-wrap gap-2">
              {folders.map((f) => (
                <li
                  key={f}
                  className="inline-flex max-w-full items-center gap-1 rounded-full bg-[var(--color-surface-3)] py-1 ps-3 pe-1 text-sm"
                >
                  <span className="truncate font-mono" dir="ltr" title={f}>
                    {f}
                  </span>
                  <button
                    type="button"
                    className="shrink-0 rounded-full p-1.5 hover:bg-[var(--color-pill)]"
                    onClick={() => saveFolders(folders.filter((x) => x !== f))}
                    aria-label={tr("library_remove_folder", { folder: f })}
                    title={tr("library_remove_folder", { folder: f })}
                  >
                    <X className="h-3.5 w-3.5" aria-hidden />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <EmptyState icon={FolderPlus} title={tr("library_no_folders_title")} body={tr("library_no_folders")} />
          )}
          {desktop ? (
            <div className="flex flex-wrap gap-2">
              <Button variant="primary" onClick={() => void pick()}>
                <FolderPlus className="h-4 w-4" aria-hidden />
                {tr("library_add_folder")}
              </Button>
            </div>
          ) : (
            <AddByPath onAdd={(p) => saveFolders([...folders, p])} />
          )}
          {notice && (
            <p role="alert" className="text-sm text-[var(--color-bad)]">
              {notice}
            </p>
          )}
        </div>
      </Card>

      {added > 0 && (
        <div
          role="status"
          className="flex items-start justify-between gap-3 rounded-[var(--radius-field)] bg-[var(--color-good-soft)] px-4 py-3 text-sm text-[var(--color-good)]"
        >
          <span>
            {tr("library_added", { count: added })}{" "}
            <Link to="/install" className="font-medium underline underline-offset-2">
              {tr("library_see_install")}
            </Link>
          </span>
          <button type="button" onClick={() => setAdded(0)} aria-label={tr("dismiss")} title={tr("dismiss")}>
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
      )}

      {scan.state !== "idle" && (
        <Card
          title={
            scan.state === "done"
              ? tr("library_count", { count: merged.packages.length, games: groups.length })
              : tr("library_packages_title")
          }
        >
          {scan.state === "scanning" && (
            <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
              <Spinner />
              {tr("library_scanning")}
            </p>
          )}
          {scan.state === "done" && (
            <div className="flex flex-col gap-4">
              {scan.errors.map((e) => (
                <ErrorCard
                  key={e.folder}
                  title={tr("library_scan_failed_title", { folder: e.folder })}
                  error={e.err}
                  onRetry={() => void run()}
                  retrying={scanning}
                />
              ))}
              {merged.truncated.map((f) => (
                <p key={f} className="text-sm text-[var(--color-warn)]">
                  {tr("library_truncated", { folder: f })}
                </p>
              ))}
              {merged.packages.length === 0 && scan.errors.length < folders.length && (
                <EmptyState icon={PackageSearch} title={tr("collection_empty_title")} body={tr("library_empty")} />
              )}

              {merged.packages.length > 0 && (
                <>
                  <div className="flex flex-wrap items-center gap-2">
                    <label className="relative min-w-48 flex-1">
                      <span className="sr-only">{tr("games_search")}</span>
                      <Search
                        className="pointer-events-none absolute start-2.5 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
                        aria-hidden
                      />
                      <input
                        type="search"
                        className={clsx(fieldClass, "w-full ps-8")}
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        placeholder={tr("games_search")}
                      />
                    </label>
                    {compared && (
                      <select
                        className={fieldClass}
                        value={filter}
                        onChange={(e) => setFilter(e.target.value as LibraryFilter)}
                        aria-label={tr("games_show")}
                      >
                        <option value="all">{tr("library_filter_all")}</option>
                        <option value="missing">{tr("library_filter_missing")}</option>
                        <option value="newer">{tr("library_filter_newer")}</option>
                      </select>
                    )}
                    {shown.length > 0 && (
                      <Button onClick={askRename} title={tr("rename_button_hint")}>
                        <PencilLine className="h-4 w-4" aria-hidden />
                        {tr("rename_button")}
                      </Button>
                    )}
                  </div>
                  {compared && (newerCount > 0 || missingCount > 0) && (
                    <div className="flex flex-wrap gap-2">
                      {filter !== "missing" && newerCount > 0 && (
                        <Button variant="primary" onClick={() => askBulk("newer")}>
                          {tr("library_install_all_newer")}
                        </Button>
                      )}
                      {filter !== "newer" && missingCount > 0 && (
                        <Button variant={filter === "missing" ? "primary" : "secondary"} onClick={() => askBulk("missing")}>
                          {tr("library_install_all_missing")}
                        </Button>
                      )}
                    </div>
                  )}
                  {shown.length === 0 ? (
                    <EmptyState
                      icon={Search}
                      body={tr("library_no_match")}
                      action={
                        <Button
                          size="sm"
                          onClick={() => {
                            setQuery("");
                            setFilter("all");
                          }}
                        >
                          {tr("games_clear_filters")}
                        </Button>
                      }
                    />
                  ) : (
                    <ul className="flex flex-col divide-y divide-[var(--color-border)]">
                      {shown.map((g) => (
                        <GroupRow
                          key={g.key}
                          addr={addr}
                          group={g}
                          compared={compared}
                          active={active}
                          onInstall={(p) => enqueue([p.path])}
                          onDetails={(p) => setDetails(p.path)}
                        />
                      ))}
                    </ul>
                  )}
                </>
              )}

              {merged.unreadable.length > 0 && (
                <details className="text-sm">
                  <summary className="cursor-pointer text-[var(--color-muted)]">
                    {tr("library_unreadable", { count: merged.unreadable.length })}
                  </summary>
                  <ul className="mt-2 flex flex-col gap-1">
                    {merged.unreadable.map((u) => (
                      <li key={u.path} className="flex flex-col">
                        <span className="truncate font-mono text-xs" dir="ltr" title={u.path}>
                          {u.path}
                        </span>
                        {u.why && <span className="text-xs text-[var(--color-muted)]">{u.why}</span>}
                      </li>
                    ))}
                  </ul>
                </details>
              )}
            </div>
          )}
        </Card>
      )}

      {details && <PackageDetailsDialog path={details} addr={addr} onClose={() => setDetails(null)} />}

      {pending && addr && (
        <PreflightDialog
          key={pending.join("\n")}
          addr={addr}
          paths={pending}
          onAdd={addChecked}
          onClose={() => setPending(null)}
        />
      )}

      {renaming && (
        <RenameDialog
          paths={renaming.paths}
          held={renaming.held}
          onClose={() => setRenaming(null)}
          onRenamed={() => void run()}
        />
      )}

      {ask && (
        <Dialog title={tr("library_confirm_title")} onClose={() => setAsk(null)}>
          <div className="flex flex-col gap-3">
            <p className="text-sm">
              {tr(ask.which === "newer" ? "library_confirm_newer" : "library_confirm_missing", {
                count: ask.paths.length,
                size: formatBytes(ask.size),
              })}
            </p>
            <p className="text-sm text-[var(--color-muted)]">{tr("install_keep_open")}</p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button onClick={() => setAsk(null)}>{tr("cancel")}</Button>
              <Button
                variant="primary"
                onClick={() => {
                  enqueue(ask.paths);
                  setAsk(null);
                }}
              >
                {tr("library_confirm_yes")}
              </Button>
            </div>
          </div>
        </Dialog>
      )}
    </div>
  );
}

function Badge({ tone, children }: { tone: BadgeTone; children: string }) {
  return (
    <span
      className={clsx(
        "inline-flex items-center rounded-full px-2 py-0.5 text-xs font-medium",
        tone === "good" && "bg-[var(--color-good-soft)] text-[var(--color-good)]",
        tone === "muted" && "bg-[var(--color-surface-3)] text-[var(--color-muted)]",
        tone === "accent" && "bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]",
        tone === "warn" && "bg-[var(--color-surface-3)] text-[var(--color-warn)]",
      )}
    >
      {children}
    </span>
  );
}

function GroupRow({
  addr,
  group,
  compared,
  active,
  onInstall,
  onDetails,
}: {
  addr?: string;
  group: LibraryGroup;
  compared: boolean;
  active: Set<string>;
  onInstall: (p: LibraryPackage) => void;
  onDetails: (p: LibraryPackage) => void;
}) {
  const tr = useTr();
  // The game's own icon first; an add-on's may show something else.
  const iconPkg =
    group.packages.find((p) => p.hasIcon && p.kind === "game") ??
    group.packages.find((p) => p.hasIcon && p.kind === "update");
  return (
    <li className="flex flex-col gap-2 py-3">
      <div className="flex items-center gap-3">
        <TitleIcon
          addr={group.installed ? addr : undefined}
          titleId={group.titleId}
          name={group.name}
          iconPkg={iconPkg}
        />
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-medium" dir="auto" title={group.name}>
            {group.name}
          </p>
          <p className="text-xs text-[var(--color-muted)]">
            {group.titleId && (
              <span className="font-mono" dir="ltr">
                {group.titleId}
              </span>
            )}
            {group.installed && group.installedVersion && (
              <>
                {group.titleId && " · "}
                {tr("library_installed_version", { version: group.installedVersion })}
              </>
            )}
          </p>
        </div>
      </div>
      <ul className="flex flex-col gap-2 sm:ms-13">
        {group.packages.map((p) => (
          <PackageRow
            key={p.path}
            pkg={p}
            installedVersion={group.installedVersion}
            canInstall={!!addr && compared}
            queued={active.has(p.path)}
            onInstall={() => onInstall(p)}
            onDetails={() => onDetails(p)}
            makeLink={packageLinkFor(p, group.packages)}
          />
        ))}
      </ul>
    </li>
  );
}

function PackageRow({
  pkg,
  installedVersion,
  canInstall,
  queued,
  onInstall,
  onDetails,
  makeLink,
}: {
  pkg: LibraryPackage;
  installedVersion: string;
  canInstall: boolean;
  queued: boolean;
  onInstall: () => void;
  onDetails: () => void;
  /** Make package with this package filled in (a game, or an update with its game). */
  makeLink: string | null;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const badge = libraryBadge(pkg, installedVersion);
  const offer = installOffer(pkg);
  const facts = [
    tr(kindKey(pkg.kind)),
    pkg.version ? tr("library_version", { version: pkg.version }) : "",
    pkg.size > 0 ? formatBytes(pkg.size) : "",
  ].filter(Boolean);
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2">
      <div className="min-w-0 flex-[1_1_12rem]">
        <p className="text-sm">
          {facts.join(" · ")}
          {pkg.kind === "addon" && pkg.title && (
            <span className="text-[var(--color-muted)]" dir="auto">
              {" · "}
              {pkg.title}
            </span>
          )}
        </p>
        <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={pkg.path}>
          {pkg.file}
        </p>
        {badge && (
          <div className="mt-1">
            <Badge tone={badge.tone}>{tr(badge.key, badge.params)}</Badge>
          </div>
        )}
      </div>
      <div className="flex flex-col items-end gap-1">
        <div className="flex flex-wrap items-center justify-end gap-2">
          <Button
            variant="ghost"
            onClick={onDetails}
            aria-label={tr("pkg_details_name", { name: pkg.file })}
            title={tr("pkg_details_name", { name: pkg.file })}
          >
            <Info className="h-4 w-4" aria-hidden />
            {tr("pkg_details")}
          </Button>
          {makeLink && (
            <Button
              variant="ghost"
              onClick={() => void navigate(makeLink)}
              title={tr(pkg.kind === "update" ? "mkpkg_library_update_hint" : "mkpkg_library_game_hint")}
              aria-label={tr("mkpkg_library_name", { name: pkg.file })}
            >
              <PackageCheck className="h-4 w-4" aria-hidden />
              {tr("nav_make_package")}
            </Button>
          )}
          {canInstall &&
            offer !== "no" &&
            (queued ? (
              <Link to="/install" className={clsx("text-sm", linkClass)}>
                {tr("library_in_list")}
              </Link>
            ) : (
              <Button
                onClick={onInstall}
                disabled={offer === "needs_game"}
                aria-label={tr("library_install_name", { name: pkg.file })}
              >
                {tr("library_install")}
              </Button>
            ))}
        </div>
        {canInstall && offer === "needs_game" && !queued && (
          <span className="text-xs text-[var(--color-muted)]">{tr("library_needs_game_hint")}</span>
        )}
      </div>
    </li>
  );
}

/** The game's icon from the PS4 when it's installed there, else the icon inside one of its
 *  packages, else its initials. */
function TitleIcon({
  addr,
  titleId,
  name,
  iconPkg,
}: {
  addr?: string;
  titleId: string;
  name: string;
  iconPkg?: LibraryPackage;
}) {
  const [failed, setFailed] = useState(false);
  const box = "h-10 w-10 shrink-0 overflow-hidden rounded-[var(--radius-field)] bg-[var(--color-surface-3)]";
  if (failed || !addr || !titleId) {
    if (iconPkg) return <PackageIcon path={iconPkg.path} hasIcon name={name} size="h-10 w-10" />;
    return (
      <span
        className={clsx(box, "flex items-center justify-center text-xs font-semibold text-[var(--color-muted)]")}
        aria-hidden
      >
        {initials(name)}
      </span>
    );
  }
  return (
    <img
      src={gameIconUrl(addr, titleId)}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      className={clsx(box, "object-cover")}
    />
  );
}

/** Without a folder window (browser): type the path of a folder on the computer running the app. */
function AddByPath({ onAdd }: { onAdd: (path: string) => void }) {
  const tr = useTr();
  const [value, setValue] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const v = value.trim();
    if (!v) return;
    onAdd(v);
    setValue("");
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-2 sm:flex-row sm:items-end">
      <label className="flex flex-1 flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("library_folder_path")}</span>
        <input
          className={clsx(fieldClass, "w-full")}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={tr("library_folder_placeholder")}
          autoComplete="off"
          spellCheck={false}
          dir="ltr"
        />
      </label>
      <BrowseEngine kind="folder" onPick={onAdd} />
      <Button type="submit" variant="primary" disabled={!value.trim()}>
        {tr("library_add_folder")}
      </Button>
    </form>
  );
}
