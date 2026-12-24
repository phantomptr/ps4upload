/**
 * The Games grid: the packages in the watched folders and what the selected PS4 has, each game
 * once, with search, filters, sort, covers or a table, and a selection to act on several at once.
 */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";
import { CheckSquare, Eye, EyeOff, FolderPlus, FolderSearch, LayoutGrid, Library, List, PackageOpen, RefreshCw, Search, Send, Server, ShieldCheck } from "lucide-react";
import {
  exportCollection,
  getCollection,
  getCollectionSettings,
  putCollectionSettings,
  type CollectionLibrary,
  type CollectionSettings,
} from "../../api/collection";
import { availableCheats, listGames, type Game } from "../../api/engine";
import { Button, EmptyState, ErrorCard, Input, OpenConnectionLink, OverflowMenu, ProgressBar, SegmentedControl, Select, Spinner, useConfirm } from "../../components";
import { ExtrasDialog } from "../../components/CollectionParts";
import { PackageDetailsDialog } from "../../components/PackageDetailsDialog";
import { PreflightDialog } from "../../components/PreflightDialog";
import { RenameDialog } from "../../components/RenameDialog";
import { ServingLinks } from "../../components/ServingLinks";
import type { PlayState } from "../../components/PlayControl";
import { MOD_KEY } from "../../components/ShortcutsOverlay";
import { logAction } from "../../lib/appLog";
import { isScanAgainKey } from "../../lib/collection";
import {
  GAMES_FILTERS,
  GAMES_SORTS,
  consoleCounts,
  filterCounts,
  gridGames,
  gridTotals,
  mergedFolders,
  viewGames,
  type ConsoleFilter,
  type GamesContext,
  type GamesFilter,
  type GamesKind,
  type GamesSort,
  type GridGame,
} from "../../lib/collectionView";
import { saveTextFile } from "../../lib/desktop";
import { errorText, needsConnection, withDetails } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { useFormatDate } from "../../lib/formatDate";
import { gamePageLink } from "../../lib/gamesTab";
import { isBusy } from "../../lib/install";
import { parseFolders } from "../../lib/library";
import { rememberedGames, rememberGames } from "../../lib/rememberedGames";
import { readLookAgain, saveLookAgain } from "../../lib/lookAgain";
import { makePackageLink } from "../../lib/packageBuild";
import { safeGetItem, safeSetItem } from "../../lib/safeStorage";
import { SHARED_EVENT } from "../../lib/sharedPrefs";
import { useGameLaunch } from "../../lib/useGameLaunch";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { startCopyChecks } from "../../state/copyChecks";
import { useShowLaunch } from "../../state/experimental";
import { useGamesView } from "../../state/gamesView";
import { useHiddenGamesStore } from "../../state/hiddenGames";
import { useInstallQueue } from "../../state/installQueue";
import { useLangStore, useTr } from "../../state/lang";
import { usePackageBuilds } from "../../state/packageBuilds";
import { usePlayTime } from "../../state/playTime";
import { pushNotice } from "../../state/toasts";
import { useRunningGame } from "../Play/game/runningGame";
import { GameCard, activityText, type GameActions, type GameActivity } from "./Card";
import { FoldersModal } from "./FoldersModal";
import { RecentlyPlayed } from "./RecentlyPlayed";
import { SendManyModal } from "./SendManyModal";
import { GamesTable } from "./Table";

/** The folders the Library kept, and Minion and the settings API still use: kept the same as the
 *  ones watched here. */
const LIBRARY_FOLDERS_KEY = "ps4upload.library.folders";

type Ps4List =
  | { state: "none" }
  | { state: "loading"; games?: Game[] }
  | { state: "ok"; games: Game[] }
  | { state: "error"; error: unknown; games?: Game[] };

interface Scan {
  lib: CollectionLibrary | null;
  running: boolean;
  error: unknown;
  at: number;
  tookMs: number;
}

export function GamesGrid({ addr }: { addr?: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const navigate = useNavigate();
  const formatWhen = useFormatDate();
  const v = useGamesView();
  const { confirm, dialog } = useConfirm();
  const queue = useInstallQueue((s) => s.items);
  const add = useInstallQueue((s) => s.add);
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);
  const builds = usePackageBuilds((s) => s.byId);

  const [settings, setSettings] = useState<CollectionSettings | null>(null);
  const [settingsErr, setSettingsErr] = useState<unknown>(null);
  const [saving, setSaving] = useState(false);
  const [scan, setScan] = useState<Scan>({ lib: null, running: false, error: null, at: 0, tookMs: 0 });
  const [ps4, setPs4] = useState<Ps4List>(addr ? { state: "loading" } : { state: "none" });
  const [foldersOpen, setFoldersOpen] = useState(false);
  const [extras, setExtras] = useState(false);
  const [renaming, setRenaming] = useState<{ paths: string[]; held: number } | null>(null);
  const [details, setDetails] = useState<string | null>(null);
  const [pending, setPending] = useState<string[] | null>(null);
  const [sendOpen, setSendOpen] = useState(false);
  const [selecting, setSelecting] = useState(false);
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set());
  const [lookAgain, setLookAgain] = useState(readLookAgain);
  const [cheatIds, setCheatIds] = useState<ReadonlySet<string> | null>(null);

  // ── reading ──────────────────────────────────────────────────────────────
  const saveSettings = useCallback(
    async (next: { folders?: string[]; onlineCovers?: boolean }) => {
      setSaving(true);
      try {
        const s = await putCollectionSettings(next);
        setSettings(s);
        if (next.folders) safeSetItem(LIBRARY_FOLDERS_KEY, JSON.stringify(s.folders));
      } catch (e) {
        pushNotice("critical", errorText(tr, e));
      } finally {
        setSaving(false);
      }
    },
    [tr],
  );

  const loadSettings = useCallback(async () => {
    try {
      let s = await getCollectionSettings();
      // The folders the Library had, and ones added to it elsewhere (Shared Folders, another
      // browser of this engine): watched here too.
      const more = mergedFolders(s.folders, parseFolders(safeGetItem(LIBRARY_FOLDERS_KEY)));
      if (more) s = await putCollectionSettings({ folders: more });
      setSettingsErr(null);
      setSettings((was) => (was && JSON.stringify(was) === JSON.stringify(s) ? was : s));
    } catch (e) {
      setSettingsErr(e);
    }
  }, []);
  useEffect(() => {
    void loadSettings();
    const again = () => void loadSettings();
    window.addEventListener(SHARED_EVENT, again);
    return () => window.removeEventListener(SHARED_EVENT, again);
  }, [loadSettings]);

  const scanSeq = useRef(0);
  const runScan = useCallback(async () => {
    const mine = ++scanSeq.current;
    const from = Date.now();
    setScan((s) => ({ ...s, running: true, error: null }));
    try {
      const lib = await getCollection(addr);
      if (scanSeq.current === mine) setScan({ lib, running: false, error: null, at: Date.now(), tookMs: Date.now() - from });
    } catch (error) {
      if (scanSeq.current === mine) setScan((s) => ({ ...s, running: false, error }));
    }
  }, [addr]);
  const listSeq = useRef(0);
  const loadPs4 = useCallback(
    async (refresh: boolean) => {
      if (!addr) return;
      const mine = ++listSeq.current;
      setPs4((p) => ({ state: "loading", games: "games" in p ? p.games : undefined }));
      try {
        const games = await listGames(addr, refresh);
        if (listSeq.current !== mine) return;
        setPs4({ state: "ok", games });
        rememberGames(addr, games);
      } catch (error) {
        if (listSeq.current === mine) setPs4((p) => ({ state: "error", error, games: "games" in p ? p.games : undefined }));
      }
    },
    [addr],
  );
  // A package finished installing: the engine has read the PS4's list again.
  useEffect(() => {
    void loadPs4(false);
  }, [loadPs4, gamesChanged]);
  const folders = settings?.folders;
  useEffect(() => {
    if (folders) void runScan();
  }, [folders, runScan, gamesChanged]);
  const refresh = useCallback(() => {
    void loadPs4(true);
    void runScan();
  }, [loadPs4, runScan]);

  // Cmd/Ctrl+R scans the folders again (listed in the shortcuts overlay).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!isScanAgainKey(e)) return;
      e.preventDefault();
      refresh();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [refresh]);
  const anyFolder = (folders?.length ?? 0) > 0;
  useEffect(() => {
    if (!lookAgain || !anyFolder) return;
    const t = setInterval(() => {
      if (document.visibilityState === "visible") void runScan();
    }, lookAgain * 1000);
    return () => clearInterval(t);
  }, [lookAgain, anyFolder, runScan]);

  // ── the games ────────────────────────────────────────────────────────────
  const lib = scan.lib;
  // The PS4 does not answer and was not read since the app opened: what was on it the last time. The
  // grid said nothing of games that are only on the PS4, and a new person was asked for a folder.
  const readNow = "games" in ps4 ? (ps4.games ?? null) : null;
  const lastSeen = useMemo(() => (addr && ps4.state === "error" && !readNow ? rememberedGames(addr) : null), [addr, ps4.state, readNow]);
  const installedGames = readNow ?? lastSeen?.games ?? null;
  const allGames = useMemo(() => gridGames(lib?.titles ?? [], installedGames), [lib, installedGames]);
  // Titles the user hid (apps, mostly) are left out of the grid and its counts; the Hidden chip
  // shows only them.
  const hiddenList = useHiddenGamesStore((s) => s.hidden);
  const setHidden = useHiddenGamesStore((s) => s.setHidden);
  const isHidden = useMemo(() => {
    const set = new Set(hiddenList);
    return (g: GridGame) => !!g.titleId && set.has(g.titleId.toUpperCase());
  }, [hiddenList]);
  const visibleGames = useMemo(() => allGames.filter((g) => !isHidden(g)), [allGames, isHidden]);
  const hiddenCount = allGames.length - visibleGames.length;
  // Nothing hidden any more: the chip goes and the grid is back on All.
  const { showHidden, set: setView } = v;
  useEffect(() => {
    if (hiddenCount === 0 && showHidden) setView({ showHidden: false });
  }, [hiddenCount, showHidden, setView]);
  const games = useMemo(
    () => (showHidden ? allGames.filter(isHidden) : visibleGames),
    [showHidden, allGames, visibleGames, isHidden],
  );
  const ps4Read = !!addr && (installedGames !== null || !!lib?.ps4);
  const runtime = useConsoleRuntime(addr);
  const firmware = runtime.light === "up" ? runtime.status?.firmware : undefined;
  const runningId = useRunningGame(addr && runtime.light === "up" ? addr : null);
  const played = usePlayTime((s) => (addr ? s.byConsole[addr] : undefined));
  const playSec = useCallback((id: string) => played?.[id]?.seconds, [played]);
  const lastPlayed = useCallback((id: string) => played?.[id]?.lastSeen, [played]);

  // The games the cheat repositories have something for: read once, when there are games.
  const askCheats = !!addr && (installedGames?.length ?? 0) > 0;
  useEffect(() => {
    if (!askCheats || !addr) return;
    let gone = false;
    availableCheats(addr, { quiet: true }).then(
      (r) => !gone && setCheatIds(new Set(r.games.filter((g) => g.entries.length > 0).map((g) => g.titleId))),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr, askCheats]);

  const ctx = useMemo<GamesContext>(
    () => ({ ps4: ps4Read, cheatIds, firmware, playSeconds: playSec, lastPlayed }),
    [ps4Read, cheatIds, firmware, playSec, lastPlayed],
  );
  const shown = useMemo(
    () =>
      viewGames(games, { search: v.search, filter: v.filter, kind: v.kind, sort: v.sort, console: v.consoleFilter }, ctx, lang),
    [games, v.search, v.filter, v.kind, v.sort, v.consoleFilter, ctx, lang],
  );
  // The other chips and the totals always count the titles not hidden.
  const counts = useMemo(() => filterCounts(visibleGames, ctx), [visibleGames, ctx]);
  const cCounts = useMemo(() => consoleCounts(games, ctx), [games, ctx]);
  const totals = useMemo(() => gridTotals(visibleGames), [visibleGames]);

  /** Packages already waiting or installing for this PS4, with how far. */
  const onList = useMemo(() => {
    const m = new Map<string, GameActivity>();
    for (const i of queue) {
      if (i.addr !== addr) continue;
      if (isBusy(i)) m.set(i.path, { phase: "installing", pct: i.length > 0 ? Math.floor((i.transferred / i.length) * 100) : null });
      else if (i.state === "waiting" && !m.has(i.path)) m.set(i.path, { phase: "queued", pct: null });
    }
    return m;
  }, [queue, addr]);
  const building = useMemo(() => {
    const m = new Map<string, GameActivity>();
    for (const b of Object.values(builds)) if (b.state === "running") m.set(b.source, { phase: "building", pct: Math.round(b.progress * 100) });
    return m;
  }, [builds]);
  const activityOf = (g: GridGame): GameActivity | null => {
    for (const c of g.copies) {
      const a = onList.get(c.path) ?? building.get(c.path);
      if (a) return a;
    }
    return null;
  };

  // ── Play and Close game ──────────────────────────────────────────────────
  const showLaunch = useShowLaunch();
  const nameOf = useCallback((id: string) => allGames.find((g) => g.titleId === id)?.name ?? id, [allGames]);
  const launcher = useGameLaunch(addr, { nameOf });
  const playOf = (g: GridGame): PlayState | undefined => {
    if (!showLaunch || !addr || !g.installed || !g.titleId || lastSeen) return undefined;
    if (launcher.stoppingId === g.titleId) return "closing";
    if (launcher.launchingId === g.titleId) return "starting";
    if (runningId === g.titleId) return "running";
    return launcher.launchingId ? "wait" : "play";
  };

  // ── actions ──────────────────────────────────────────────────────────────
  const convert = useCallback(
    (list: GridGame[]) => {
      const sources = list.map((g) => g.copies.find((c) => c.kind === "game")?.path).filter((p): p is string => !!p);
      if (sources.length === 1) void navigate(makePackageLink(sources[0]));
      else if (sources.length > 1) void navigate("/workshop", { state: { sources } });
    },
    [navigate],
  );
  const check = useCallback(
    (list: GridGame[]) => {
      const paths = list.flatMap((g) => packagePaths(g));
      void startCopyChecks(paths).then((ok) => {
        if (ok) pushNotice("info", `${tr("collection.check_many", { n: paths.length })}. ${tr("collection.check_many_body")}`);
      });
    },
    [tr],
  );
  const launcherRef = useRef(launcher);
  useLayoutEffect(() => {
    launcherRef.current = launcher;
  });
  // The cards are memoised: callbacks that never change, reading the latest launcher.
  const actions = useMemo<GameActions>(
    () => ({
      open: (g) => {
        if (g.titleId) void navigate(gamePageLink(g.titleId));
        else if (g.copies[0]) setDetails(g.copies[0].path);
      },
      install: (paths) => setPending(paths),
      convert,
      check,
      details: (path) => setDetails(path),
      play: (g) => void launcherRef.current.launch({ titleId: g.titleId, titleName: g.name }),
      stop: (g) => void launcherRef.current.stop({ titleId: g.titleId, titleName: g.name }),
      toggle: (key) =>
        setSelected((prev) => {
          const next = new Set(prev);
          if (next.has(key)) next.delete(key);
          else next.add(key);
          return next;
        }),
    }),
    [navigate, convert, check],
  );
  const picked = useMemo(() => shown.filter((g) => selected.has(g.key)), [shown, selected]);
  const allPicked = shown.length > 0 && picked.length === shown.length;
  const endSelect = () => {
    setSelecting(false);
    setSelected(new Set());
  };
  // What each button can work on: counted on it, and it is off when there is nothing.
  const sendable = picked.filter((g) => g.copies.length > 0).length;
  const convertible = picked.filter((g) => g.copies.some((c) => c.kind === "game")).length;
  const checkable = picked.flatMap(packagePaths).length;
  const withCount = (text: string, n: number) => (n > 0 ? `${text} (${n})` : text);
  // Unhide when every pick is already hidden (the Hidden chip is on). Kept by title ID.
  const pickedIds = picked.filter((g) => !!g.titleId);
  const pickedAllHidden = pickedIds.length > 0 && pickedIds.every(isHidden);
  const hidePicked = () => {
    setHidden(
      pickedIds.map((g) => g.titleId),
      !pickedAllHidden,
    );
    endSelect();
  };
  const queueAll = async (which: "addons" | "missing") => {
    const list = which === "addons" ? games.filter((g) => g.installed) : shown.filter((g) => !g.installed);
    const paths = list.flatMap((g) => g.installNext).filter((p) => !onList.has(p));
    if (!addr) return;
    if (paths.length === 0) {
      pushNotice("info", tr("collection_next_nothing"));
      return;
    }
    const ok = await confirm({
      title: tr(which === "addons" ? "collection.update_all_title" : "library_confirm_title"),
      body: which === "addons" ? tr("collection.update_all_body", { n: paths.length }) : tr("library_confirm_missing", { count: paths.length, size: formatBytes(list.reduce((n, g) => n + g.installNextSize, 0)) }),
      confirmLabel: tr("collection.update_all_go"),
    });
    if (!ok) return;
    logAction(`games: ${paths.length} package(s) to the install list (${which})`);
    add(addr, "computer", paths);
    said(paths.length);
  };
  const said = (n: number) =>
    pushNotice("info", tr("collection.queued", { n }), { label: tr("library_see_install"), onClick: () => void navigate("/send") });
  const askRename = () => {
    const listed = new Set(queue.filter((i) => i.source === "computer" && (i.state === "waiting" || isBusy(i))).map((i) => i.path));
    const all = shown.flatMap(packagePaths);
    const paths = all.filter((p) => !listed.has(p));
    setRenaming({ paths, held: all.length - paths.length });
  };
  const save = async (format: "csv" | "md" | "json") => {
    try {
      const text = await exportCollection(format, addr);
      const where = await saveTextFile(`ps4-games.${format}`, tr("collection_export_title"), text);
      if (where === null) return;
      logAction(`games: list saved as ${format}`);
      if (where) pushNotice("success", tr("collection_exported_to", { path: where }));
    } catch (e) {
      pushNotice("critical", withDetails(tr, "collection_export_failed", e));
    }
  };

  // ── words ────────────────────────────────────────────────────────────────
  const filterLabel: Record<GamesFilter, string> = {
    all: tr("collection.filter.all"),
    duplicates: tr("collection.filter.duplicates"),
    cheats: tr("collection.filter.cheats"),
    pkg: tr("collection.filter.pkg"),
    folder: tr("collection.filter.folder"),
  };
  const sortLabel: Record<GamesSort, string> = {
    "title-asc": tr("collection.sort.title_asc"),
    "title-desc": tr("collection.sort.title_desc"),
    "id-asc": tr("collection.sort.id_asc"),
    "id-desc": tr("collection.sort.id_desc"),
    "added-desc": tr("collection.sort.added_desc"),
    "added-asc": tr("collection.sort.added_asc"),
    "size-desc": tr("collection.sort.size_desc"),
    "size-asc": tr("collection.sort.size_asc"),
    "locations-desc": tr("collection.sort.locations_desc"),
    "played-desc": tr("collection.sort.played_desc"),
  };
  const consoleChips: [ConsoleFilter, string, number, string?][] = [
    ["any", tr("collection.console_any"), cCounts.any],
    ["installed", tr("collection.console_installed"), cCounts.installed, tr("collection.console_installed_hint")],
    ["missing", tr("collection.console_missing"), cCounts.missing, tr("collection.console_missing_hint")],
    ["addons", tr("collection.console_addons"), cCounts.addons, tr("collection.console_addons_hint")],
    ["unplayed", tr("collection.console_unplayed"), cCounts.unplayed, tr("collection.console_unplayed_hint")],
    ["firmware", tr("collection.console_firmware"), cCounts.firmware],
  ];

  if (settingsErr && !settings) return <ErrorCard error={settingsErr} onRetry={() => void loadSettings()} />;

  const anyCopies = totals.items > 0;
  const loading = !settings || (scan.running && !lib) || (ps4.state === "loading" && !ps4.games);
  const nothing = allGames.length === 0;
  const ps4Error = ps4.state === "error" ? ps4.error : null;
  /** The line above the grid that has something to add to the PS4, if any: its button is the main one
   *  then, not Scan's. */
  const offer = !ps4Read
    ? null
    : cCounts.addons > 0
      ? "addons"
      : v.consoleFilter === "missing" && shown.some((g) => g.installNext.length > 0)
        ? "missing"
        : null;

  return (
    <div className="flex flex-col" role="region" aria-label={tr("nav_games")}>
      <div className="mb-5 flex flex-wrap items-center justify-end gap-2">
        <ServingLinks />
        <Button
          size="sm"
          // Without a folder there is only the PS4's list to read again: a small thing.
          variant={anyFolder && !offer ? "primary" : "secondary"}
          loading={scan.running || ps4.state === "loading"}
          leftIcon={<RefreshCw size={12} aria-hidden />}
          onClick={refresh}
          aria-keyshortcuts="Meta+R Control+R"
          title={tr("collection_scan_hint", { keys: `${MOD_KEY}+R` })}
        >
          {tr(anyFolder ? "collection.scan" : "refresh")}
        </Button>
        <Button size="sm" leftIcon={anyFolder ? <FolderSearch size={12} aria-hidden /> : <FolderPlus size={12} aria-hidden />} onClick={() => setFoldersOpen(true)} disabled={!settings}>
          {tr(anyFolder ? "collection.folders" : "collection.add_folder")}
        </Button>
        {!nothing && (
          <OverflowMenu
            items={[
              ...(anyCopies
                ? [
                    { label: tr("collection.org_menu"), title: tr("rename_button_hint"), onSelect: askRename },
                    { label: tr("collection_extras_button"), title: tr("collection_extras_hint"), onSelect: () => setExtras(true) },
                  ]
                : []),
              { label: tr("collection.export_csv"), onSelect: () => void save("csv") },
              { label: tr("collection.export_md"), onSelect: () => void save("md") },
              { label: tr("collection.export_json"), onSelect: () => void save("json") },
              ...(ps4Read && cCounts.addons > 0 ? [{ label: tr("collection.update_all"), onSelect: () => void queueAll("addons") }] : []),
            ]}
          />
        )}
      </div>

      {addr && (
        <div className="mb-5 empty:hidden">
          <RecentlyPlayed addr={addr} games={allGames} runningId={runningId} />
        </div>
      )}
      {!addr && (
        <p className="mb-4 text-sm text-[var(--color-muted)]">
          {tr("collection_no_ps4")}{" "}
          <Link to="/connection" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
            {tr("open_connection")}
          </Link>
        </p>
      )}

      {ps4Error !== null && (
        <div className="mb-4">
          <ErrorCard
            error={ps4Error}
            onRetry={() => void loadPs4(true)}
            action={needsConnection(ps4Error) ? <OpenConnectionLink /> : undefined}
          />
        </div>
      )}
      {lastSeen && (
        <p className="mb-4 text-sm text-[var(--color-muted)]" data-testid="games-last-seen">
          {tr("games_last_seen", { when: formatWhen(lastSeen.at) }, `This is what was on it on ${formatWhen(lastSeen.at)}.`)}
        </p>
      )}
      {!!scan.error && (
        <div className="mb-4">
          <ErrorCard title={tr("collection.scan_failed")} error={scan.error} onRetry={() => void runScan()} />
        </div>
      )}
      {lib && (lib.missingFolders.length > 0 || lib.sourceErrors.length > 0 || lib.truncated.length > 0) && (
        <div className="mb-4 rounded-2xl border border-[var(--glass-edge)] bg-[var(--color-warn-soft)] px-3 py-2 text-xs">
          {lib.missingFolders.length > 0 && (
            <p>
              {tr("collection.missing_roots", { paths: lib.missingFolders.join(", ") })}{" "}
              <button type="button" className="font-medium underline" onClick={() => setFoldersOpen(true)}>
                {tr("collection.folders")}
              </button>
            </p>
          )}
          {lib.sourceErrors.map((e) => (
            <p key={e.folder}>{tr("collection_source_error", { folder: e.folder, error: e.why })}</p>
          ))}
          {lib.truncated.map((f) => (
            <p key={f}>{tr("library_truncated", { folder: f })}</p>
          ))}
        </div>
      )}

      {scan.running ? <ScanProgress /> : <LastScan at={scan.at} tookMs={scan.tookMs} show={anyFolder && !!lib} />}

      {nothing && !loading ? (
        anyFolder || ps4Error !== null ? (
          ps4Error === null && <EmptyState icon={Search} title={tr("collection.none")} />
        ) : (
          <EmptyState
            fill
            icon={Library}
            headingTag="h2"
            title={tr("collection.empty_title")}
            body={tr("collection_no_folders")}
            action={
              <div className="flex flex-wrap justify-center gap-2">
                <Button variant="primary" leftIcon={<FolderPlus size={14} aria-hidden />} onClick={() => setFoldersOpen(true)}>
                  {tr("collection.add_folder")}
                </Button>
                <Button leftIcon={<Server size={14} aria-hidden />} onClick={() => void navigate("/shared-folders")}>
                  {tr("collection.add_nas_folder")}
                </Button>
              </div>
            }
          />
        )
      ) : nothing ? (
        <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Spinner size={14} />
          {tr(addr ? "games_reading" : "collection.loading")}
        </p>
      ) : (
        <>
          <div className="mb-5 grid grid-cols-2 gap-3 sm:grid-cols-6 xl:grid-cols-5" data-testid="games-stats">
            {anyCopies ? (
              <>
                <Stat label={tr("collection.stat.games")} value={String(totals.games)} />
                <Stat label={tr("collection.stat.copies")} value={String(totals.items)} />
                <Stat label={tr("collection.stat.size")} value={formatBytes(totals.size)} />
                <Stat row="two" label={tr("collection.stat.duplicates")} value={String(totals.duplicates)} />
                <Stat wide row="two" label={tr("collection.stat.reclaimable")} value={formatBytes(totals.reclaimable)} hint={tr("collection.stat.reclaimable_hint")} />
              </>
            ) : (
              <>
                <Stat label={tr("games_filter_games")} value={String(totals.games)} />
                <Stat label={tr("games_filter_apps")} value={String(totals.apps)} />
                <Stat wide label={tr("collection.stat.size")} value={formatBytes(totals.installedSize)} />
              </>
            )}
          </div>

          <div className="mb-3 flex flex-wrap items-end gap-2">
            <div className="min-w-[12rem] flex-1">
              <Input
                block
                type="search"
                leftIcon={<Search size={14} aria-hidden />}
                value={v.search}
                onChange={(e) => v.set({ search: e.target.value })}
                placeholder={tr("collection.search")}
                aria-label={tr("collection.search_label")}
              />
            </div>
            <SegmentedControl
              ariaLabel={tr("games_show")}
              value={v.kind}
              onChange={(x) => v.set({ kind: x as GamesKind })}
              segments={[
                { value: "all", label: tr("collection.platform_all") },
                { value: "game", label: tr("games_filter_games") },
                { value: "app", label: tr("games_filter_apps") },
              ]}
            />
            <Select
              block={false}
              aria-label={tr("collection.sort")}
              value={v.sort}
              onChange={(e) => v.set({ sort: e.target.value as GamesSort })}
              options={GAMES_SORTS.map((s) => ({ value: s, label: sortLabel[s] }))}
            />
            <SegmentedControl
              ariaLabel={tr("collection.view")}
              value={v.view}
              onChange={(x) => v.set({ view: x as "grid" | "table" })}
              segments={[
                { value: "grid", label: tr("collection.view_grid"), icon: LayoutGrid },
                { value: "table", label: tr("collection.view_table"), icon: List },
              ]}
            />
            <Button
              size="sm"
              variant={selecting ? "primary" : "secondary"}
              leftIcon={<CheckSquare size={13} aria-hidden />}
              aria-pressed={selecting}
              onClick={() => (selecting ? endSelect() : setSelecting(true))}
            >
              {tr(selecting ? "collection.select_done" : "collection.select")}
            </Button>
          </div>

          {(hiddenCount > 0 || GAMES_FILTERS.some((f) => f !== "all" && counts[f] > 0)) && (
            <div className="mb-4 flex flex-wrap gap-2" role="group" aria-label={tr("collection.filters")}>
              {GAMES_FILTERS.filter((f) => f === "all" || counts[f] > 0 || v.filter === f).map((f) => (
                <Chip key={f} on={!showHidden && v.filter === f} label={filterLabel[f]} n={counts[f]} onClick={() => v.set({ filter: f, showHidden: false })} />
              ))}
              {/* Only while something is hidden. */}
              {hiddenCount > 0 && (
                <Chip
                  on={showHidden}
                  icon={<EyeOff size={12} aria-hidden />}
                  label={tr("games.hidden_tag")}
                  n={hiddenCount}
                  hint={tr("games.hidden_chip_hint")}
                  testId="games-hidden-chip"
                  onClick={() => v.set({ showHidden: !showHidden, filter: "all" })}
                />
              )}
            </div>
          )}
          {ps4Read && (
            <div className="mb-5 flex flex-wrap items-center gap-2" role="group" aria-label={tr("collection.console_filters")}>
              <span className="me-1 text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">
                {tr(ps4.state === "loading" ? "collection.console_reading" : "collection.console_on")}
              </span>
              {consoleChips
                .filter(([f, , n]) => f === "any" || f === "installed" || f === "missing" || n > 0 || v.consoleFilter === f)
                .map(([f, label, n, hint]) => (
                  <Chip key={f} on={v.consoleFilter === f} label={label} n={n} hint={hint} onClick={() => v.set({ consoleFilter: f })} />
                ))}
            </div>
          )}
          {offer === "addons" && (
            <Banner
              text={tr("collection.uptodate_banner_v2", { u: cCounts.update, d: cCounts.dlc })}
              button={tr("collection.update_all")}
              onClick={() => void queueAll("addons")}
            />
          )}
          {ps4Read && v.consoleFilter === "missing" && shown.some((g) => g.installNext.length > 0) && (
            <Banner main={offer === "missing"} text={tr("collection.console_missing_hint")} button={tr("library_install_all_missing")} onClick={() => void queueAll("missing")} />
          )}

          {shown.length === 0 ? (
            <EmptyState
              icon={Search}
              title={tr("collection.no_match")}
              action={
                <Button size="sm" onClick={() => v.set({ search: "", filter: "all", kind: "all", consoleFilter: "any", showHidden: false })}>
                  {tr("games_clear_filters")}
                </Button>
              }
            />
          ) : v.view === "grid" ? (
            <div className="grid grid-cols-2 gap-x-3 gap-y-5 sm:grid-cols-[repeat(auto-fill,minmax(12rem,1fr))] sm:gap-x-5 sm:gap-y-7" data-testid="games-grid">
              {shown.map((g) => (
                <GameCard
                  key={g.key}
                  game={g}
                  actions={actions}
                  addr={addr}
                  firmware={firmware}
                  activity={activityText(activityOf(g))}
                  hasCheats={!!cheatIds?.has(g.titleId)}
                  playSec={playSec(g.titleId)}
                  running={!!g.titleId && runningId === g.titleId}
                  play={playOf(g)}
                  selecting={selecting}
                  selected={selected.has(g.key)}
                />
              ))}
            </div>
          ) : (
            <GamesTable
              games={shown}
              actions={actions}
              addr={addr}
              firmware={firmware}
              cheatIds={cheatIds}
              playSec={playSec}
              selecting={selecting}
              selected={selected}
              playOf={playOf}
            />
          )}
          {lib && lib.unreadable.length > 0 && (
            <details className="mt-5 text-sm">
              <summary className="cursor-pointer text-[var(--color-muted)]">{tr("library_unreadable", { count: lib.unreadable.length })}</summary>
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
        </>
      )}

      {selecting && (
        // The selection's actions, kept in view while the grid scrolls.
        <div
          className="sticky bottom-3 z-20 mt-4 flex flex-wrap items-center gap-2 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-float)] px-4 py-3 text-sm shadow-lg backdrop-blur"
          data-testid="games-selection"
        >
          <span className="me-auto tabular-nums">{tr("collection.selected_n", { n: picked.length })}</span>
          <Button size="sm" variant="ghost" onClick={() => setSelected(allPicked ? new Set() : new Set(shown.map((g) => g.key)))}>
            {allPicked ? tr("collection.select_none") : tr("collection.select_all", { n: shown.length })}
          </Button>
          <Button size="sm" variant="primary" leftIcon={<Send size={13} aria-hidden />} disabled={sendable === 0} onClick={() => setSendOpen(true)}>
            {withCount(tr("collection.send_many"), sendable)}
          </Button>
          <Button
            size="sm"
            leftIcon={<PackageOpen size={13} aria-hidden />}
            disabled={convertible === 0}
            onClick={() => convert(picked)}
          >
            {withCount(tr("collection.convert_many"), convertible)}
          </Button>
          <Button size="sm" leftIcon={<ShieldCheck size={13} aria-hidden />} disabled={checkable === 0} onClick={() => check(picked)}>
            {withCount(tr("collection.check_many_go"), checkable)}
          </Button>
          <Button
            size="sm"
            leftIcon={pickedAllHidden ? <Eye size={13} aria-hidden /> : <EyeOff size={13} aria-hidden />}
            disabled={pickedIds.length === 0}
            onClick={hidePicked}
          >
            {pickedAllHidden ? tr("collection.unhide_many") : tr("collection.hide_many")}
          </Button>
        </div>
      )}

      {sendOpen && (
        <SendManyModal
          games={picked.filter((g) => g.copies.length > 0)}
          addr={addr}
          onClose={() => setSendOpen(false)}
          onSent={() => {
            setSendOpen(false);
            endSelect();
          }}
        />
      )}
      {foldersOpen && settings && (
        <FoldersModal
          settings={settings}
          missing={lib?.missingFolders ?? []}
          busy={saving}
          lookAgain={lookAgain}
          onLookAgain={(s) => {
            setLookAgain(s);
            saveLookAgain(s);
          }}
          onChange={(n) => void saveSettings(n)}
          onClose={() => setFoldersOpen(false)}
        />
      )}
      {extras && <ExtrasDialog onClose={() => setExtras(false)} onRemoved={() => void runScan()} />}
      {renaming && <RenameDialog paths={renaming.paths} held={renaming.held} onClose={() => setRenaming(null)} onRenamed={() => void runScan()} />}
      {details && <PackageDetailsDialog path={details} addr={addr} onClose={() => setDetails(null)} />}
      {pending && addr && (
        <PreflightDialog
          key={pending.join("\n")}
          addr={addr}
          paths={pending}
          onAdd={(paths, over) => {
            if (!paths.length) return;
            add(addr, "computer", paths, over);
            logAction(`games: ${paths.length} package(s) to the install list`);
            said(paths.length);
          }}
          onClose={() => setPending(null)}
        />
      )}
      {dialog}
      {launcher.dialogs}
    </div>
  );
}

/** The packages among a game's copies: a game folder is neither checked nor renamed. */
function packagePaths(g: GridGame): string[] {
  return g.copies.filter((c) => !c.folder).map((c) => c.path);
}

function Chip({
  on,
  label,
  n,
  hint,
  icon,
  testId,
  onClick,
}: {
  on: boolean;
  label: string;
  n: number;
  hint?: string;
  icon?: ReactNode;
  testId?: string;
  onClick: () => void;
}) {
  return (
    <button type="button" aria-pressed={on} onClick={onClick} title={hint} className="chip min-h-9 gap-1.5 px-4 text-xs font-medium" data-testid={testId}>
      {icon}
      {label}
      <span className="tabular-nums text-[var(--color-muted)]">{n}</span>
    </button>
  );
}

function Banner({ text, button, main = true, onClick }: { text: string; button: string; /** The page's main button. */ main?: boolean; onClick: () => void }) {
  return (
    <div className="surface-panel mb-5 flex flex-wrap items-center gap-3 !rounded-[var(--radius-card)] px-5 py-3 text-sm">
      <span className="min-w-0 flex-1 basis-[12rem]">{text}</span>
      <Button size="sm" variant={main ? "primary" : "secondary"} onClick={onClick}>
        {button}
      </Button>
    </div>
  );
}

/** The scan under way. */
function ScanProgress() {
  const tr = useTr();
  return (
    <section aria-live="polite" data-testid="collection-scan-progress" className="surface-panel mb-4 !rounded-[var(--radius-card)] px-4 py-3">
      <div className="flex items-center gap-2 text-sm">
        <Spinner size={14} />
        <span className="min-w-0 flex-1 truncate font-medium">{tr("collection.scan_phase_finding")}</span>
      </div>
      <div className="mt-2.5">
        <ProgressBar label={tr("collection.scan_phase_finding")} value={null} />
      </div>
    </section>
  );
}

/** When the last scan ended and how long it took. */
function LastScan({ at, tookMs, show }: { at: number; tookMs: number; show: boolean }) {
  const tr = useTr();
  const date = useFormatDate();
  if (!show || !at) return null;
  const s = Math.max(1, Math.round(tookMs / 1000));
  const took = s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${s % 60}s`;
  return (
    <p className="mb-3 text-xs text-[var(--color-muted)]" data-testid="collection-last-scan">
      {tr("collection.last_scan_took", { when: date(at), took })}
    </p>
  );
}

const SPAN = { three: "sm:col-span-2", two: "sm:col-span-3" } as const;

function Stat({ label, value, hint, wide, row = "three" }: { label: string; value: string; hint?: string; wide?: boolean; row?: "three" | "two" }) {
  return (
    <div className={`surface-panel !rounded-[var(--radius-card)] min-w-0 px-4 py-3 xl:col-span-1 ${SPAN[row]} ${wide ? "col-span-2" : ""}`} title={hint}>
      <div className="text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">{label}</div>
      <div className="mt-0.5 whitespace-nowrap text-lg font-semibold tracking-[-0.01em] tabular-nums" dir="ltr">
        {value}
      </div>
    </div>
  );
}
