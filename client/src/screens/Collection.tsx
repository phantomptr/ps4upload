/**
 * Collection: every PS4 game you have in one place: the packages in the folders it watches on
 * this computer and the games on the PS4, one card per game (with its updates and add-ons), what
 * the PS4 has of each, extra copies, and the list as CSV or JSON. A card opens the game's page.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate } from "react-router";
import clsx from "clsx";
import { Copy, Download, PackagePlus, PackageSearch, RefreshCw, Search, LayoutGrid, Rows3 } from "lucide-react";
import {
  exportCollection,
  getCollection,
  getCollectionSettings,
  putCollectionSettings,
  type CollectionLibrary,
  type CollectionSettings,
  type CollectionTitle,
} from "../api/collection";
import { Button, EmptyState, ErrorCard, SkeletonRows, Spinner } from "../components";
import { MOD_KEY } from "../components/ShortcutsOverlay";
import { Card } from "../components/Card";
import { Badge } from "../components/Badge";
import { CollectionCover, CollectionFolders, ExtrasDialog, fieldClass } from "../components/CollectionParts";
import { ConsoleLine } from "../components/NeedConsole";
import { PreflightDialog } from "../components/PreflightDialog";
import { logAction } from "../lib/appLog";
import {
  filterTitles,
  isScanAgainKey,
  nextToInstall,
  seedFolders,
  stateBadge,
  type CollectionFilter,
  type CollectionSort,
} from "../lib/collection";
import { saveTextFile } from "../lib/desktop";
import { errorText, withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { gamePageLink } from "../lib/gamesTab";
import { isBusy } from "../lib/install";
import { parseFolders } from "../lib/library";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

/** The Library screen's folders (the Collection starts from them once). */
const LIBRARY_FOLDERS_KEY = "ps4upload.library.folders";
const SEEDED_KEY = "ps4upload.collection.seeded";

const linkClass = "font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline";

type Loaded =
  | { state: "loading" }
  | { state: "error"; err: unknown }
  | { state: "ready"; lib: CollectionLibrary; again?: boolean };

/** The Collection: the Games screen's second tab (screens/GamesScreen.tsx). */
export default function Collection() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="flex flex-col gap-4">
      {ps4 ? (
        <ConsoleLine name={ps4.name} addr={ps4.addr} />
      ) : (
        <p className="text-sm text-[var(--color-muted)]">
          {tr("collection_no_ps4")}{" "}
          <Link to="/connection" className={linkClass}>
            {tr("open_connection")}
          </Link>
        </p>
      )}
      <CollectionView addr={ps4?.addr} />
    </div>
  );
}

function CollectionView({ addr }: { addr?: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [settings, setSettings] = useState<CollectionSettings | null>(null);
  const [settingsErr, setSettingsErr] = useState<unknown>(null);
  const [saving, setSaving] = useState(false);
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<CollectionFilter>("all");
  const [sort, setSort] = useState<CollectionSort>("name");
  // Covers or a table, as on the sibling app; kept between visits.
  const [view, setViewState] = useState<"covers" | "table">(() =>
    safeGetItem(VIEW_KEY) === "table" ? "table" : "covers",
  );
  const setView = (v: "covers" | "table") => {
    setViewState(v);
    safeSetItem(VIEW_KEY, v);
  };
  const [extras, setExtras] = useState(false);
  const [notice, setNotice] = useState("");
  const [pending, setPending] = useState<string[] | null>(null);
  const [added, setAdded] = useState(0);
  const items = useInstallQueue((s) => s.items);
  const add = useInstallQueue((s) => s.add);
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);
  const seq = useRef(0);
  /** Goes up on Retry after the settings could not be read. */
  const [settingsTry, setSettingsTry] = useState(0);

  // The settings, and the Library's folders the first time.
  useEffect(() => {
    let gone = false;
    (async () => {
      try {
        let s = await getCollectionSettings();
        const seed = seedFolders(
          s.folders,
          parseFolders(safeGetItem(LIBRARY_FOLDERS_KEY)),
          safeGetItem(SEEDED_KEY) === "1",
        );
        if (seed) s = await putCollectionSettings({ folders: seed });
        safeSetItem(SEEDED_KEY, "1");
        if (!gone) setSettings(s);
      } catch (e) {
        if (!gone) setSettingsErr(e);
      }
    })();
    return () => {
      gone = true;
    };
  }, [settingsTry]);

  const run = useCallback(async () => {
    const mine = ++seq.current;
    setLoaded((prev) => (prev.state === "ready" ? { ...prev, again: true } : { state: "loading" }));
    try {
      const lib = await getCollection(addr);
      if (seq.current === mine) setLoaded({ state: "ready", lib });
    } catch (err) {
      if (seq.current === mine) setLoaded({ state: "error", err });
    }
  }, [addr]);

  useEffect(() => {
    if (settings) void run();
  }, [settings, run, gamesChanged]);

  // Cmd/Ctrl+R scans the folders again (listed in the shortcuts overlay).
  const ready = !!settings;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!isScanAgainKey(e)) return;
      e.preventDefault();
      if (ready) void run();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [ready, run]);

  const change = async (next: { folders?: string[]; onlineCovers?: boolean }) => {
    setSaving(true);
    try {
      setSettings(await putCollectionSettings(next));
      setNotice("");
    } catch (e) {
      setNotice(errorText(tr, e));
    } finally {
      setSaving(false);
    }
  };

  const active = useMemo(
    () => new Set(items.filter((i) => i.addr === addr && (i.state === "waiting" || isBusy(i))).map((i) => i.path)),
    [items, addr],
  );

  const lib = loaded.state === "ready" ? loaded.lib : null;
  const shown = useMemo(
    () => (lib ? filterTitles(lib.titles, query, filter, sort, lang) : []),
    [lib, query, filter, sort, lang],
  );

  const save = async (format: "csv" | "json") => {
    try {
      const text = await exportCollection(format, addr);
      const where = await saveTextFile(`ps4-games.${format}`, tr("collection_export_title"), text);
      if (where !== null) {
        logAction(`collection: list saved as ${format}`);
        setNotice(where ? tr("collection_exported_to", { path: where }) : "");
      }
    } catch (e) {
      setNotice(withDetails(tr, "collection_export_failed", e));
    }
  };

  const install = (t: CollectionTitle) => {
    const { paths } = nextToInstall(t, active);
    if (addr && paths.length) setPending(paths);
  };

  if (settingsErr) {
    return (
      <ErrorCard
        error={settingsErr}
        onRetry={() => {
          setSettingsErr(null);
          setSettingsTry((n) => n + 1);
        }}
      />
    );
  }
  if (!settings) {
    return (
      <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
        <Spinner />
        {tr("collection_loading")}
      </p>
    );
  }

  const scanning = loaded.state === "loading" || (loaded.state === "ready" && !!loaded.again);

  return (
    <div className="flex flex-col gap-4">
      <CollectionFolders settings={settings} onChange={(n) => void change(n)} busy={saving} />

      {added > 0 && (
        <p role="status" className="rounded-[var(--radius-field)] bg-[var(--color-good-soft)] px-4 py-3 text-sm text-[var(--color-good)]">
          {tr("library_added", { count: added })}{" "}
          <Link to="/install" className="font-medium underline underline-offset-2">
            {tr("library_see_install")}
          </Link>
        </p>
      )}
      {notice && (
        <p role="status" className="text-sm text-[var(--color-muted)]">
          {notice}
        </p>
      )}

      <Card
        title={
          lib
            ? tr("collection_count", {
                games: lib.totals.titles,
                packages: lib.totals.packages,
                size: formatBytes(lib.totals.size),
              })
            : tr("collection_games_title")
        }
        actions={
          <>
            <Button
              onClick={() => void run()}
              loading={scanning}
              leftIcon={<RefreshCw className="h-4 w-4" aria-hidden />}
              aria-keyshortcuts="Meta+R Control+R"
              title={tr("collection_scan_hint", { keys: `${MOD_KEY}+R` })}
            >
              {tr("library_scan_again")}
            </Button>
            {lib && lib.titles.length > 0 && (
              <>
                <Button onClick={() => setExtras(true)} title={tr("collection_extras_hint")}>
                  <Copy className="h-4 w-4" aria-hidden />
                  {tr("collection_extras_button")}
                </Button>
                <Button onClick={() => void save("csv")}>
                  <Download className="h-4 w-4" aria-hidden />
                  {tr("collection_export_csv")}
                </Button>
                <Button onClick={() => void save("json")}>
                  <Download className="h-4 w-4" aria-hidden />
                  {tr("collection_export_json")}
                </Button>
              </>
            )}
          </>
        }
      >
        {loaded.state === "loading" && (
          <div aria-busy="true" className="flex flex-col gap-2">
            <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
              <Spinner />
              {tr("library_scanning")}
            </p>
            <SkeletonRows rows={4} rowClassName="h-16" />
          </div>
        )}
        {loaded.state === "error" && <ErrorCard error={loaded.err} onRetry={() => void run()} />}
        {lib && (
          <div className="flex flex-col gap-4">
            {lib.ps4Error && addr && (
              <p role="alert" className="text-sm text-[var(--color-warn)]">
                {tr("collection_ps4_error", { error: lib.ps4Error })}
              </p>
            )}
            {lib.missingFolders.map((f) => (
              <p key={f} className="text-sm text-[var(--color-warn)]">
                {tr("collection_folder_missing", { folder: f })}
              </p>
            ))}
            {lib.sourceErrors.map((e) => (
              <p key={e.folder} className="text-sm text-[var(--color-warn)]">
                {tr("collection_source_error", { folder: e.folder, error: e.why })}
              </p>
            ))}
            {lib.truncated.map((f) => (
              <p key={f} className="text-sm text-[var(--color-warn)]">
                {tr("library_truncated", { folder: f })}
              </p>
            ))}
            {lib.ps4 && (
              <p className="text-sm text-[var(--color-muted)]">
                {tr("collection_summary", {
                  updates: lib.totals.updateAvailable,
                  missing: lib.totals.notInstalled,
                  only: lib.totals.onPs4Only,
                })}
              </p>
            )}
            {lib.totals.reclaimable > 0 && (
              <p className="text-sm text-[var(--color-muted)]">
                {tr("collection_reclaimable", { size: formatBytes(lib.totals.reclaimable) })}{" "}
                <button type="button" className={linkClass} onClick={() => setExtras(true)}>
                  {tr("collection_extras_button")}
                </button>
              </p>
            )}
            {lib.titles.length === 0 ? (
              <EmptyState
                icon={PackageSearch}
                title={tr("collection_empty_title")}
                body={tr(settings.folders.length ? "collection_empty" : "collection_no_folders")}
              />
            ) : (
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
                  <select
                    className={fieldClass}
                    value={filter}
                    onChange={(e) => setFilter(e.target.value as CollectionFilter)}
                    aria-label={tr("games_show")}
                  >
                    <option value="all">{tr("library_filter_all")}</option>
                    {lib.ps4 && <option value="on_ps4">{tr("collection_filter_on_ps4")}</option>}
                    {lib.ps4 && <option value="update_available">{tr("collection_filter_updates")}</option>}
                    {lib.ps4 && <option value="not_installed">{tr("library_filter_missing")}</option>}
                    <option value="extras">{tr("collection_filter_extras")}</option>
                  </select>
                  <select
                    className={fieldClass}
                    value={sort}
                    onChange={(e) => setSort(e.target.value as CollectionSort)}
                    aria-label={tr("collection_sort")}
                  >
                    <option value="name">{tr("collection_sort_name")}</option>
                    <option value="size">{tr("collection_sort_size")}</option>
                  </select>
                  <div role="group" aria-label={tr("collection_view")} className="flex gap-1">
                    {(
                      [
                        ["covers", LayoutGrid, "collection_view_covers"],
                        ["table", Rows3, "collection_view_table"],
                      ] as const
                    ).map(([v, Icon, label]) => (
                      <button
                        key={v}
                        type="button"
                        aria-pressed={view === v}
                        onClick={() => setView(v)}
                        className="chip min-h-10 gap-1.5 px-3 text-xs"
                        title={tr(label)}
                      >
                        <Icon className="h-4 w-4" aria-hidden />
                        <span className="max-sm:sr-only">{tr(label)}</span>
                      </button>
                    ))}
                  </div>
                </div>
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
                ) : view === "table" ? (
                  <CollectionTable titles={shown} />
                ) : (
                  <ul className="grid grid-cols-2 gap-3 sm:grid-cols-[repeat(auto-fill,minmax(10.5rem,1fr))]">
                    {shown.map((t) => (
                      <TitleCard
                        key={t.titleId || t.copies[0]?.path || t.name}
                        title={t}
                        addr={addr}
                        active={active}
                        onInstall={() => install(t)}
                      />
                    ))}
                  </ul>
                )}
              </>
            )}
            {lib.unreadable.length > 0 && (
              <details className="text-sm">
                <summary className="cursor-pointer text-[var(--color-muted)]">
                  {tr("library_unreadable", { count: lib.unreadable.length })}
                </summary>
                <ul className="mt-2 flex flex-col gap-1">
                  {lib.unreadable.map((u) => (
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

      {extras && <ExtrasDialog onClose={() => setExtras(false)} onRemoved={() => void run()} />}

      {pending && addr && (
        <PreflightDialog
          key={pending.join("\n")}
          addr={addr}
          paths={pending}
          onAdd={(paths) => {
            if (!paths.length) return;
            add(addr, "computer", paths);
            logAction(`collection: ${paths.length} package(s) to the install list`);
            setAdded(paths.length);
          }}
          onClose={() => setPending(null)}
        />
      )}
    </div>
  );
}

function TitleCard({
  title: t,
  addr,
  active,
  onInstall,
}: {
  title: CollectionTitle;
  addr?: string;
  active: Set<string>;
  onInstall: () => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const badge = stateBadge(t);
  const next = nextToInstall(t, active);
  const open = t.titleId ? () => void navigate(gamePageLink(t.titleId)) : undefined;
  const versions = [
    t.installed?.version && tr("collection_on_ps4_version", { version: t.installed.version }),
    t.newestVersion && t.copies.length > 0 && tr("collection_newest_here", { version: t.newestVersion }),
  ].filter(Boolean);
  return (
    <li className="surface-panel flex flex-col overflow-hidden">
      <button
        type="button"
        onClick={open}
        disabled={!open}
        className="flex flex-col text-start disabled:cursor-default"
        aria-label={tr("collection_open_name", { name: t.name })}
      >
        <CollectionCover titleId={t.titleId} name={t.name} addr={t.installed ? addr : undefined} className="w-full" />
        <span className="flex flex-col gap-1 p-3">
          <span className="line-clamp-2 text-sm font-medium" title={t.name}>
            {t.name}
          </span>
          {t.titleId && <span className="font-mono text-xs text-[var(--color-muted)]">{t.titleId}</span>}
          {versions.length > 0 && <span className="text-xs text-[var(--color-muted)]">{versions.join(" · ")}</span>}
          <span className="flex flex-wrap gap-1">
            {badge && <Badge tone={badge.tone}>{tr(badge.key, badge.params)}</Badge>}
            {t.missingAddOns > 0 && <Badge tone="good">{tr("collection_addons_missing", { count: t.missingAddOns })}</Badge>}
            {t.copies.some((c) => c.extra) && <Badge tone="warn">{tr("collection_has_extras")}</Badge>}
          </span>
        </span>
      </button>
      {addr && next.paths.length > 0 && (
        <div className="mt-auto px-3 pb-3">
          <Button
            variant="primary"
            className="w-full"
            onClick={onInstall}
            aria-label={tr("collection_install_name", { name: t.name })}
          >
            <PackagePlus className="h-4 w-4" aria-hidden />
            {tr("collection_install_next", { count: next.paths.length })}
          </Button>
        </div>
      )}
    </li>
  );
}

const VIEW_KEY = "ps4upload.collection.view.v1";

/** The collection as a table: one row per game; a row opens the game's page. */
function CollectionTable({ titles }: { titles: CollectionTitle[] }) {
  const tr = useTr();
  const navigate = useNavigate();
  return (
    <div className="overflow-x-auto rounded-[var(--radius-card)] border border-[var(--glass-edge)]" data-testid="collection-table">
      <table className="w-full text-sm">
        <thead className="bg-[var(--color-surface-raised)] text-start text-xs text-[var(--color-muted)]">
          <tr>
            <th className="px-3 py-2 text-start font-medium">{tr("files_col_name")}</th>
            <th className="px-3 py-2 text-start font-medium">{tr("collection_col_id")}</th>
            <th className="px-3 py-2 text-start font-medium">{tr("collection_col_on_ps4")}</th>
            <th className="px-3 py-2 text-start font-medium">{tr("collection_col_copies")}</th>
            <th className="px-3 py-2 text-end font-medium">{tr("files_col_size")}</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-[var(--color-border)]">
          {titles.map((t) => {
            const badge = stateBadge(t);
            const open = t.titleId ? () => void navigate(gamePageLink(t.titleId)) : undefined;
            return (
              <tr key={t.titleId || t.copies[0]?.path || t.name} className={open ? "cursor-pointer hover:bg-[var(--color-surface-3)]" : ""} onClick={open}>
                <td className="max-w-[18rem] px-3 py-2">
                  {open ? (
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        open();
                      }}
                      className="truncate text-start font-medium hover:underline"
                      title={t.name}
                    >
                      {t.name}
                    </button>
                  ) : (
                    <span className="truncate font-medium">{t.name}</span>
                  )}
                </td>
                <td className="px-3 py-2 font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                  {t.titleId}
                </td>
                <td className="px-3 py-2 text-xs">
                  {badge ? <Badge tone={badge.tone}>{tr(badge.key, badge.params)}</Badge> : t.installed?.version ?? "—"}
                </td>
                <td className="px-3 py-2 tabular-nums">{t.copies.length}</td>
                <td className="px-3 py-2 text-end tabular-nums" dir="ltr">
                  {formatBytes(t.size)}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

