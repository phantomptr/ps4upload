/**
 * A game's page: its cover and where it is, the next step, every saved PS4 with what it has of
 * it, the selected PS4's copy and what could be wrong with it, and every copy on this computer.
 * Its cheats, saves, add-ons and updates have a tab each; the last two follow an install from the
 * list to "on the PS4".
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useLocation, useNavigate, useParams, useSearchParams } from "react-router";
import {
  ArrowLeft,
  ArrowRight,
  CircleDot,
  Copy,
  Download,
  Hammer,
  HardDrive,
  Images,
  Info,
  MonitorPlay,
  Package,
  PackageCheck,
  PackagePlus,
  PencilLine,
  Play,
  Save,
  Share2,
  Shield,
  ShieldCheck,
  Square,
  Trash2,
} from "lucide-react";
import { canUninstallAddOn, uninstallAddOn } from "../../api/addonUninstall";
import { getCollectionSettings, getCollectionTitle, removeCopies, type CollectionAddOn, type CollectionCopy, type CollectionTitle } from "../../api/collection";
import { listGames, listSources, parseSourcePath } from "../../api/engine";
import { Badge, Button, Card, ErrorCard, OverflowMenu, PageHeader, Spinner, Tabs, tabId, useConfirm } from "../../components";
import { CollectionCover, ExtrasDialog } from "../../components/CollectionParts";
import { CoverFrame, CoverTag } from "../../components/GameIconFrame";
import { NeedConsole } from "../../components/NeedConsole";
import { PackageDetailsDialog } from "../../components/PackageDetailsDialog";
import { PreflightDialog } from "../../components/PreflightDialog";
import { RenameDialog } from "../../components/RenameDialog";
import { logAction } from "../../lib/appLog";
import { nextToInstall, stateBadge } from "../../lib/collection";
import { firmwareShortfall, updateFor } from "../../lib/collectionView";
import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import {
  addOnCopy,
  addOnSections,
  doneIds,
  GAME_TABS,
  gameTab,
  installPhases,
  justInstalled,
  updateCopies,
  withInstalled,
  withoutAddOns,
  type GameTab,
  type InstallPhase,
} from "../../lib/gameTabs";
import { GAMES_LINK } from "../../lib/gamesTab";
import { isBusy } from "../../lib/install";
import { installOffer } from "../../lib/library";
import { useGameLaunch } from "../../lib/useGameLaunch";
import { makePackageLink, packageLinkFor } from "../../lib/packageBuild";
import { errorWords, useActivity } from "../../state/activity";
import { useConsolesStore } from "../../state/consoles";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { refreshCopyChecks, startCopyChecks } from "../../state/copyChecks";
import { useInstallQueue } from "../../state/installQueue";
import { useShowLaunch } from "../../state/experimental";
import { useTr } from "../../state/lang";
import { usePackageBuilds } from "../../state/packageBuilds";
import { useRpPairing } from "../../state/rpPairing";
import { useSelectedConsole } from "../../state/selectedConsole";
import { pushNotice } from "../../state/toasts";
import { useRunningGame } from "../Play/game/runningGame";
import { useStreamLaunch } from "../Play/game/streamLaunch";
import { GameCheats } from "../Cheats";
import { OfflineBackups } from "../../components/OfflineBackups";
import { SavesView } from "../Saves";
import { PickPackage } from "./PickPackage";
import { SharePanel } from "../Share/SharePanel";
import { CardTitle } from "./CardTitle";
import { ConsolesCard } from "./ConsolesCard";
import { CopyRow, PhaseLabel } from "./CopyRow";
import { GameDoctorCard } from "./GameDoctorCard";
import { GameLeftovers } from "./GameLeftovers";
import { OnThisPs4Card } from "./OnThisPs4Card";
import { PlayedLine } from "./PlayedLine";
import { RenameCopyDialog } from "./RenameCopyDialog";
import { useOnConsoles } from "./useOnConsoles";

type Loaded =
  | { state: "loading" }
  | { state: "error"; err: unknown }
  | {
      state: "ready";
      title: CollectionTitle;
      ps4: boolean;
      ps4Error: string | null;
      /** The installs that had ended when this was read: it shows them. */
      read: ReadonlySet<string>;
    };

export default function GameHub() {
  const tr = useTr();
  const { titleId = "" } = useParams();
  const ps4 = useSelectedConsole();
  const addr = ps4?.addr;
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);

  // A newer read wins over an older one still on its way.
  const seq = useRef(0);
  const load = useCallback(async () => {
    const mine = ++seq.current;
    const read = doneIds(useInstallQueue.getState().items);
    try {
      const r = await getCollectionTitle(titleId, addr);
      if (seq.current === mine) setLoaded({ state: "ready", ...r, read });
    } catch (err) {
      // A read again that fails leaves the page (and what is open on it) as it was.
      if (seq.current === mine) setLoaded((was) => (was.state === "ready" ? was : { state: "error", err }));
    }
  }, [titleId, addr]);

  useEffect(() => {
    void load();
  }, [load, gamesChanged]);

  // Back to wherever the page was opened from; Games when it was opened directly.
  const navigate = useNavigate();
  const back = (
    <button
      type="button"
      data-testid="game-back"
      onClick={() => {
        const idx = (window.history.state as { idx?: number } | null)?.idx ?? 0;
        void (idx > 0 ? navigate(-1) : navigate(GAMES_LINK));
      }}
      className="-mb-1 inline-flex min-h-9 items-center gap-1.5 self-start rounded-full px-3 text-sm font-medium text-[var(--color-muted)] transition-colors hover:bg-[var(--color-surface)] hover:text-[var(--color-text)]"
    >
      <ArrowLeft size={15} className="rtl:rotate-180" aria-hidden />
      {tr("game_hub_back_games")}
    </button>
  );

  if (loaded.state !== "ready") {
    return (
      <div className="app-page flex flex-col gap-4">
        {back}
        <PageHeader title={titleId} />
        {loaded.state === "loading" ? (
          <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Spinner />
            {tr("library_scanning")}
          </p>
        ) : (
          <ErrorCard
            error={loaded.err}
            onRetry={() => {
              setLoaded({ state: "loading" });
              void load();
            }}
          />
        )}
      </div>
    );
  }
  return (
    <div className="app-page flex flex-col gap-4">
      {back}
      <Hub
        key={`${addr ?? ""} ${titleId}`}
        title={loaded.title}
        read={loaded.read}
        ps4={loaded.ps4}
        ps4Error={loaded.ps4Error}
        addr={addr}
        name={ps4?.name}
        reload={load}
      />
    </div>
  );
}

function Hub({
  title: loadedTitle,
  read,
  ps4,
  ps4Error,
  addr,
  name,
  reload,
}: {
  title: CollectionTitle;
  read: ReadonlySet<string>;
  ps4: boolean;
  ps4Error: string | null;
  addr?: string;
  name?: string;
  reload: () => Promise<void>;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const items = useInstallQueue((s) => s.items);
  const add = useInstallQueue((s) => s.add);
  const [pending, setPending] = useState<{ addr: string; paths: string[] } | null>(null);
  const [details, setDetails] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ paths: string[]; held: number } | null>(null);
  const [renamingCopy, setRenamingCopy] = useState<CollectionCopy | null>(null);
  const [extras, setExtras] = useState(false);
  // The grid's "Share…" opens it on arrival.
  const location = useLocation();
  const [sharing, setSharing] = useState(() => (location.state as { share?: boolean } | null)?.share === true);
  const consoles = useConsolesStore((s) => s.consoles);
  const { confirm, dialog } = useConfirm();
  const [trash, setTrash] = useState(true);
  useEffect(() => {
    let gone = false;
    getCollectionSettings({ quiet: true }).then(
      (c) => !gone && setTrash(c.trash),
      () => undefined,
    );
    // Checks started elsewhere (the grid) show here too.
    void refreshCopyChecks();
    return () => {
      gone = true;
    };
  }, []);
  const light = useConsoleRuntime(addr);
  const running = useRunningGame(addr && light.light === "up" ? addr : null) === loadedTitle.titleId;

  const [params, setParams] = useSearchParams();
  // The Ask bar's Install: this page's own install question, once. Used up at once, so coming back
  // does not ask again.
  const wantsInstall = params.get("install") !== null;
  const tab = gameTab(params.get("tab"));
  const setTab = (id: string) =>
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        if (id === "overview") q.delete("tab");
        else q.set("tab", id);
        return q;
      },
      { replace: true },
    );

  const phases = useMemo(() => installPhases(items, addr), [items, addr]);
  const active = useMemo(() => new Set(phases.keys()), [phases]);
  // The installs seen under way: one that ends says "on the PS4" at once, before the PS4's games
  // have been read again.
  const [followed, setFollowed] = useState<ReadonlySet<string>>(() => new Set());
  useEffect(() => {
    const now = items.filter((i) => i.addr === addr && (i.state === "waiting" || isBusy(i))).map((i) => i.id);
    setFollowed((prev) => (now.every((id) => prev.has(id)) ? prev : new Set([...prev, ...now])));
  }, [items, addr]);
  // Add-ons deleted from the PS4 since `of` was read.
  const [deleted, setDeleted] = useState<{ of: CollectionTitle; ids: Set<string> } | null>(null);
  const t = useMemo(
    () =>
      withInstalled(
        withoutAddOns(loadedTitle, deleted?.of === loadedTitle ? deleted.ids : new Set()),
        ps4 ? justInstalled(items, addr, followed, read) : new Set(),
      ),
    [loadedTitle, deleted, items, addr, followed, read, ps4],
  );
  const updates = updateCopies(t.copies);
  const tabLabels: Record<GameTab, string> = {
    overview: tr("game_tab_overview"),
    cheats: tr("nav_cheats"),
    saves: tr("game_tab_saves"),
    addons: tr("collection_addons_title"),
    updates: tr("game_tab_updates"),
  };
  const tabIcons = { overview: Info, cheats: Shield, saves: Save, addons: Package, updates: Download };
  const tabCounts: Record<GameTab, number> = { overview: 0, cheats: 0, saves: 0, addons: t.addOns.length, updates: updates.length };
  const onDeleted = (contentId: string) => {
    setDeleted((d) => ({ of: loadedTitle, ids: new Set([...(d?.of === loadedTitle ? d.ids : []), contentId]) }));
    if (!addr) return;
    void readPs4().catch(() => undefined);
  };

  const next = nextToInstall(t, active);
  useEffect(() => {
    if (!wantsInstall) return;
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("install");
        return q;
      },
      { replace: true },
    );
    if (addr && next.paths.length) setPending({ addr, paths: next.paths });
  }, [wantsInstall, setParams, addr, next.paths]);
  const badge = stateBadge(t);
  const extraCount = t.copies.filter((c) => c.extra).length;

  const copyRow = (c: CollectionCopy) => (
    <CopyRow
      key={c.path}
      copy={c}
      installedVersion={t.installed?.version ?? ""}
      canInstall={!!addr && ps4}
      phase={phases.get(c.path) ?? null}
      makeLink={packageLinkFor(c, t.copies)}
      trash={trash}
      onInstall={() => addr && setPending({ addr, paths: [c.path] })}
      onDetails={() => setDetails(c.path)}
      onRemove={() => void remove(c)}
      onRename={() => setRenamingCopy(c)}
    />
  );

  const remove = async (c: CollectionCopy) => {
    // A server has no Trash: a copy there is deleted for good.
    const on = c.origin === "source" ? parseSourcePath(c.path) : null;
    const server = on ? ((await listSources().catch(() => [])).find((x) => x.id === on.id)?.name ?? on.id) : "";
    const toTrash = trash && !on;
    const yes = await confirm({
      title: tr(toTrash ? "collection.trash_one_title" : "collection.delete_one_title", { name: c.file }),
      body: on
        ? tr("collection.delete_server_body", { size: formatBytes(c.size), server })
        : `${c.folder ? `${tr("collection.delete_folder_note")} ` : ""}${tr(toTrash ? "collection.trash_body" : "collection.delete_body", { size: formatBytes(c.size) })}`,
      danger: true,
      confirmLabel: tr(toTrash ? "collection.trash_go" : "collection.delete_go"),
    });
    if (!yes) return;
    try {
      const r = await removeCopies([c.path], !toTrash);
      logAction(`game: copy ${toTrash ? "moved to the trash" : "deleted"}`);
      const failed = r.failed[0];
      if (failed && (on || failed.code)) {
        pushNotice(
          "critical",
          failed.code === "in_use"
            ? tr("collection.remove_in_use", { name: c.file })
            : failed.code === "holds_others"
              ? tr("collection.remove_holds_others", { name: c.file })
              : failed.code === "read_only"
              ? tr("collection.remove_read_only_server", { server })
              : failed.code === "offline"
                ? tr("collection.remove_offline", { server })
                : `${tr("collection.delete_failed", { n: 1 })}: ${failed.why}`,
        );
      } else if (failed) pushNotice("critical", `${tr(toTrash ? "collection.trash_failed" : "collection.delete_failed", { n: r.failed.length })}: ${failed.why}`);
      else pushNotice("success", tr(toTrash ? "collection.trash_done" : "collection.delete_done", { n: r.removed.length }));
      await reload();
    } catch (e) {
      pushNotice("critical", errorText(tr, e));
    }
  };
  /** The PS4's list again, for this page and the grid. */
  const readPs4 = async () => {
    if (!addr) return;
    await listGames(addr, true);
    useInstallQueue.setState((x) => ({ gamesChanged: x.gamesChanged + 1 }));
    await reload();
  };
  const others = consoles.filter((c) => c.addr !== addr);
  const { known, read: readOther } = useOnConsoles(t.titleId, others.map((c) => c.addr));
  const consoleName = name || tr("ps4_default_name");
  const onHere = t.installed
    ? tr("game_summary_installed", { name: consoleName, version: t.installed.version })
    : // Only when its games were read: a PS4 that does not answer says nothing.
      ps4
      ? tr("game_summary_not_installed", { name: consoleName })
      : "";
  const summary = [
    onHere,
    ...others
      .filter((c) => known[c.addr])
      .map((c) => {
        const version = known[c.addr].version;
        const on = c.name || c.addr;
        return version === null ? tr("game_summary_not_on", { name: on }) : version ? tr("game_summary_on_v", { name: on, v: version }) : tr("game_summary_on", { name: on });
      }),
  ].filter(Boolean);
  const need = t.installed ? null : firmwareShortfall(t, light.status?.firmware);

  const askRename = () => {
    const listed = new Set(
      items.filter((i) => i.source === "computer" && (i.state === "waiting" || isBusy(i))).map((i) => i.path),
    );
    const all = t.copies.filter((c) => !c.folder).map((c) => c.path);
    const paths = all.filter((p) => !listed.has(p));
    setRenaming({ paths, held: all.length - paths.length });
  };

  return (
    <>
      {dialog}
      <header className="glass relative overflow-hidden rounded-[var(--radius-panel)] p-5 sm:p-7" data-testid="game-hero">
        <div aria-hidden className="dot-texture pointer-events-none absolute -end-10 -top-10 h-64 w-96" />
        <div className="relative flex flex-col gap-5 sm:flex-row sm:items-center sm:gap-7">
          <CoverFrame
            className="w-36 shrink-0 sm:w-44"
            overlay={
              <span className="absolute start-2 top-2">
                <CoverTag tone="ps4">{t.kind === "app" ? tr("games_kind_app") : "PS4"}</CoverTag>
              </span>
            }
          >
            <CollectionCover titleId={t.titleId} name={t.name} addr={t.installed ? addr : undefined} className="h-full w-full" />
          </CoverFrame>
          <div className="min-w-0 flex-1">
            <h1 className="text-[1.875rem] leading-[1.08] font-bold tracking-[-0.035em] [overflow-wrap:anywhere] sm:text-[2.75rem]">{t.name}</h1>
            <div className="mt-4 flex flex-wrap items-center gap-2 text-sm">
              <span className="chip min-h-8 px-3 font-mono text-xs" dir="ltr">
                {t.titleId}
              </span>
              {t.installed && t.installed.size > 0 && (
                <span className="chip min-h-8 px-3 text-xs" dir="ltr">
                  {formatBytes(t.installed.size)}
                </span>
              )}
              {running && (
                <span className="chip min-h-8 gap-1.5 px-3 text-xs text-[var(--color-good)]">
                  <CircleDot size={12} className="animate-pulse" aria-hidden />
                  {tr("installed_badge_playing")}
                </span>
              )}
              <button type="button" className="chip min-h-8 gap-1.5 px-3 text-xs" onClick={() => void navigate(`/captures?game=${encodeURIComponent(t.name)}`)}>
                <Images className="h-3.5 w-3.5" aria-hidden />
                {tr("nav_captures")}
              </button>
              {addr && (
                <button type="button" className="chip min-h-8 gap-1.5 px-3 text-xs" onClick={() => setSharing(true)} data-testid="game-share">
                  <Share2 className="h-3.5 w-3.5" aria-hidden />
                  {tr("share_with_friend")}
                </button>
              )}
              {badge && <Badge tone={badge.tone}>{tr(badge.key, badge.params)}</Badge>}
            </div>
            {addr && <PlayedLine addr={addr} titleId={t.titleId} />}
            {summary.length > 0 && (
              <p className="mt-3 text-sm text-[var(--color-muted)]" data-testid="game-summary">
                {summary.join(" · ")}
              </p>
            )}
          </div>
        </div>
      </header>

      <Tabs
        tabs={GAME_TABS.map((id) => ({
          id,
          label: tabLabels[id],
          icon: tabIcons[id],
          badge: tabCounts[id] || undefined,
        }))}
        value={tab}
        onChange={setTab}
        ariaLabel={tr("game_tabs")}
        idPrefix="game"
        panelId="game-panel"
      />
      <div id="game-panel" role="tabpanel" aria-labelledby={tabId("game", tab)} className="flex flex-col gap-4">
      {tab === "cheats" && (addr ? <GameCheats key={addr} addr={addr} titleId={t.titleId} /> : <NeedConsole />)}
      {tab === "saves" && (addr ? <SavesView key={addr} addr={addr} name={name} only={t.titleId} /> : (
        <>
          <NeedConsole />
          <OfflineBackups only={t.titleId} nameOf={() => t.name} />
        </>
      ))}
      {(tab === "cheats" || tab === "saves") && addr && ps4 && (
        <p className="-mb-1 text-xs text-[var(--color-muted)]" data-testid="game-tab-console">
          {tr(t.installed ? "game_tab_on" : "game_tab_not_on", { name: consoleName })}
        </p>
      )}
      {tab === "overview" && (
        // One column on a phone; on a wide window the PS4s beside this computer's copies.
        <div className="grid gap-4 xl:grid-cols-2 xl:items-start">
          <div className="xl:col-span-2">
            <NextStep
              title={t}
              ps4={!!addr && ps4}
              consoleName={consoleName}
              paths={next.paths}
              size={next.size}
              onInstall={() => addr && setPending({ addr, paths: next.paths })}
            />
          </div>
          {addr && !ps4 && (
            <p role="alert" className="error-text text-sm text-[var(--color-warn)] xl:col-span-2">
              {tr("collection_ps4_error", { error: ps4Error ?? "" })}
            </p>
          )}
          <div className="grid min-w-0 gap-4">
            <ConsolesCard
              titleId={t.titleId}
              consoles={consoles}
              selected={addr}
              here={addr && ps4 ? { version: t.installed ? t.installed.version : null, next: next.paths, location: t.installed?.location } : undefined}
              canInstall={t.copies.length > 0}
              known={known}
              read={readOther}
              readHere={readPs4}
              play={addr && t.installed ? <GamePlay addr={addr} titleId={t.titleId} name={t.name} /> : null}
              onInstall={(to, paths) => setPending({ addr: to, paths })}
            />
            {addr && ps4 && t.installed && (
              <OnThisPs4Card addr={addr} consoleName={consoleName} title={t} running={running} onChanged={() => void readPs4().catch(() => undefined)} />
            )}
            {addr && t.kind === "game" && (t.installed || ps4) && <GameDoctorCard key={addr} addr={addr} title={t} />}
            {addr && ps4 && <GameLeftovers key={`clean ${addr}`} addr={addr} titleId={t.titleId} />}
          </div>
          <div className="grid min-w-0 gap-4">
            <Card>
              <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                <CardTitle icon={HardDrive}>{tr("collection_copies_title", { count: t.copies.length })}</CardTitle>
                {t.copies.length > 0 && (
                  <span className="flex flex-wrap items-center gap-2">
                    {t.copies.length > 1 && (
                      <Button size="sm" leftIcon={<ShieldCheck size={13} aria-hidden />} onClick={() => void startCopyChecks(t.copies.filter((c) => !c.folder).map((c) => c.path))} title={tr("collection.check_hint")}>
                        {tr("copycheck.all")}
                      </Button>
                    )}
                    <Button size="sm" leftIcon={<PencilLine size={13} aria-hidden />} onClick={askRename} title={tr("rename_button_hint")}>
                      {tr("rename_button")}
                    </Button>
                    {extraCount > 0 && (
                      <Button size="sm" leftIcon={<Copy size={13} aria-hidden />} onClick={() => setExtras(true)}>
                        {tr("collection_extras_button")}
                      </Button>
                    )}
                  </span>
                )}
              </div>
              {need && light.status?.firmware && <p className="mb-3 text-sm text-[var(--color-warn)]">{tr("pkg_warn_firmware", { required: need, firmware: light.status.firmware })}</p>}
              {t.copies.length === 0 ? (
                <p className="text-sm text-[var(--color-muted)]">{tr("collection_no_copies")}</p>
              ) : (
                <ul className="flex flex-col gap-2">{t.copies.map(copyRow)}</ul>
              )}
            </Card>
            <BuildsCard title={t} onInstall={addr && ps4 ? (path) => setPending({ addr, paths: [path] }) : undefined} />
          </div>
        </div>
      )}
      {tab === "updates" && (
        <Card title={tr("game_tab_updates")}>
          {updates.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("game_updates_none")}</p>
          ) : (
            <ul className="flex flex-col gap-2">{updates.map(copyRow)}</ul>
          )}
          {addr && <PickPackage titleId={t.titleId} addr={addr} onPick={(path) => setPending({ addr, paths: [path] })} />}
        </Card>
      )}
      {tab === "addons" && (
        <AddOnsTab
          title={t}
          addr={addr}
          ps4={ps4}
          phases={phases}
          onInstall={(path) => addr && setPending({ addr, paths: [path] })}
          onDeleted={onDeleted}
        />
      )}
      </div>

      {sharing && addr && (
        <SharePanel target={{ titleId: t.titleId, title: t.name, addr, start: null }} onClose={() => setSharing(false)} />
      )}
      {details && <PackageDetailsDialog path={details} addr={addr} onClose={() => setDetails(null)} />}
      {renaming && (
        <RenameDialog
          paths={renaming.paths}
          held={renaming.held}
          onClose={() => setRenaming(null)}
          onRenamed={() => void reload()}
        />
      )}
      {renamingCopy && (
        <RenameCopyDialog copy={renamingCopy} onClose={() => setRenamingCopy(null)} onRenamed={() => void reload()} />
      )}
      {extras && <ExtrasDialog titleId={t.titleId} onClose={() => setExtras(false)} onRemoved={() => void reload()} />}
      {pending && (
        <PreflightDialog
          key={`${pending.addr} ${pending.paths.join("\n")}`}
          addr={pending.addr}
          paths={pending.paths}
          onAdd={(paths) => {
            if (!paths.length) return;
            add(pending.addr, "computer", paths);
            logAction(`game: ${paths.length} package(s) of ${t.titleId} to an install list`);
            const to = consoles.find((c) => c.addr === pending.addr);
            pushNotice("info", tr("game_queued_on", { n: paths.length, name: to?.name || pending.addr }), {
              label: tr("library_see_install"),
              onClick: () => void navigate("/send"),
            });
          }}
          onClose={() => setPending(null)}
        />
      )}
    </>
  );
}

/** Where the game is, and the one thing to do next. */
function NextStep({
  title: t,
  ps4,
  consoleName,
  paths,
  size,
  onInstall,
}: {
  title: CollectionTitle;
  /** The selected PS4's games were read. */
  ps4: boolean;
  consoleName: string;
  /** What to install on it. */
  paths: string[];
  size: number;
  onInstall: () => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const n = t.copies.length;
  const where = n === 0 ? tr("game_where_none_here") : n === 1 ? tr("game_where_here_one", { size: formatBytes(t.size) }) : tr("game_where_here", { n, size: formatBytes(t.size) });
  const update = updateFor(t);
  let step: { text: string; action?: string; icon?: typeof Download; run?: () => void };
  if (!ps4) step = { text: tr("collection_next_no_ps4") };
  else if (t.state === "needs_game") step = { text: tr("collection_next_needs_game") };
  else if (paths.length > 0)
    step = {
      text: !t.installed
        ? tr("game_next_send", { name: consoleName })
        : update !== null
          ? tr("game_next_update", { v: update, name: consoleName })
          : tr("collection_next_install", { count: paths.length, size: formatBytes(size) }),
      action: tr("collection_install_next", { count: paths.length }),
      icon: PackagePlus,
      run: onInstall,
    };
  else if (n > 0) step = { text: tr("collection_next_nothing") };
  else step = { text: tr("collection_next_no_copies") };
  return (
    <div className="flex flex-col gap-2">
      <div className="surface-panel flex flex-wrap items-center gap-3 !rounded-[var(--radius-card)] px-5 py-3 text-sm" data-testid="game-next-step">
        <span className="min-w-0 flex-1 basis-[12rem]">
          <span className="text-[var(--color-muted)]">{where}</span>
          <ArrowRight size={12} className="mx-2 inline text-[var(--color-muted)] rtl:rotate-180" aria-hidden />
          {step.text}
        </span>
        {step.run && (
          <Button size="sm" variant="primary" leftIcon={step.icon && <step.icon size={13} aria-hidden />} onClick={step.run}>
            {step.action}
          </Button>
        )}
      </div>
      {t.merge && (
        <div className="surface-panel flex flex-wrap items-center gap-3 !rounded-[var(--radius-card)] px-5 py-3 text-sm">
          <span className="min-w-0 flex-1 basis-[12rem]">{tr("collection_merge_hint", { version: t.merge.version })}</span>
          <Button size="sm" leftIcon={<PackageCheck size={13} aria-hidden />} onClick={() => void navigate(makePackageLink(t.merge!.game, t.merge!.update))}>
            {tr("collection_merge_button")}
          </Button>
        </div>
      )}
    </div>
  );
}

/** What Workshop made (or is making) of this game's copies, with Install for a finished package. */
function BuildsCard({ title: t, onInstall }: { title: CollectionTitle; onInstall?: (path: string) => void }) {
  const tr = useTr();
  const navigate = useNavigate();
  const byId = usePackageBuilds((s) => s.byId);
  const mine = useMemo(() => {
    const here = new Set(t.copies.map((c) => c.path));
    return Object.values(byId)
      .filter((b) => here.has(b.source) || (!!b.update && here.has(b.update)))
      .sort((a, b) => b.startedMs - a.startedMs);
  }, [byId, t.copies]);
  if (mine.length === 0) return null;
  const words = { running: "game_build_running", done: "game_build_done", failed: "game_build_failed", cancelled: "cq_cancelled" } as const;
  return (
    <Card>
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <CardTitle icon={Hammer}>{tr("game_builds_title_v2", { n: mine.length })}</CardTitle>
        <Button size="sm" onClick={() => void navigate("/workshop")}>
          {tr("open_workshop")}
        </Button>
      </div>
      <ul className="flex flex-col gap-1.5" data-testid="game-builds">
        {mine.map((b) => (
          <li key={b.id} className="flex flex-wrap items-center gap-2 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface)] px-3.5 py-2.5 text-xs">
            <span className={b.state === "failed" ? "text-[var(--color-bad)]" : b.state === "done" ? "text-[var(--color-good)]" : "text-[var(--color-muted)]"} title={b.error}>
              {tr(words[b.state])}
              {b.state === "running" ? ` ${Math.round(b.progress * 100)}%` : ""}
            </span>
            <span className="min-w-0 flex-1 truncate font-mono text-[0.6875rem] text-[var(--color-muted)]" dir="ltr" title={b.output}>
              {b.output}
            </span>
            {b.state === "done" && b.make === "pkg" && onInstall && (
              <Button size="sm" leftIcon={<Download size={13} aria-hidden />} onClick={() => onInstall(b.output)}>
                {tr("library_install")}
              </Button>
            )}
          </li>
        ))}
      </ul>
    </Card>
  );
}

/**
 * Play (start it and stream it here), Launch on PS4 (on the TV alone) and Close game, for a game
 * the PS4 has. Only where launching is turned on (Settings › Experimental). Not paired for Remote
 * Play: Launch on PS4 leads, and Play here opens Play's setup.
 */
function GamePlay({ addr, titleId, name }: { addr: string; titleId: string; name: string }) {
  const show = useShowLaunch();
  return show ? <GamePlayButtons addr={addr} titleId={titleId} name={name} /> : null;
}

function GamePlayButtons({ addr, titleId, name }: { addr: string; titleId: string; name: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  const { paired } = useRpPairing(addr);
  const running = useRunningGame(addr) === titleId;
  const launcher = useGameLaunch(addr);
  const launching = launcher.launchingId === titleId;
  const stopping = launcher.stoppingId === titleId;
  const target = { titleId, titleName: name };
  return (
    <div className="flex flex-wrap gap-2" data-testid="game-play">
      {running ? (
        <Button variant="danger" loading={stopping} disabled={stopping} leftIcon={<Square className="h-3.5 w-3.5" aria-hidden />} onClick={() => void launcher.stop(target)}>
          {stopping ? tr("installed_stopping", undefined, "Closing…") : tr("installed_stop", undefined, "Close game")}
        </Button>
      ) : (
        <>
          {paired && (
            <Button
              variant="primary"
              disabled={launching}
              leftIcon={<MonitorPlay className="h-4 w-4" aria-hidden />}
              onClick={() => {
                // Play it on Remote Play: the stream starts (waking the console), then the game,
                // on the Play screen.
                useStreamLaunch.getState().request(addr, target);
                void navigate("/play");
              }}
              data-testid="game-play-stream"
            >
              {tr("game_play_here", undefined, "Play")}
            </Button>
          )}
          <Button
            variant={paired ? "secondary" : "primary"}
            loading={launching}
            disabled={launching}
            leftIcon={<Play className="h-4 w-4" aria-hidden />}
            onClick={() => void launcher.launch(target)}
            data-testid="game-launch"
          >
            {launching ? tr("game_hub_launching", undefined, "Starting…") : tr("game_launch_on_ps4", undefined, "Launch on PS4")}
          </Button>
          {paired === false && (
            <Button variant="ghost" leftIcon={<MonitorPlay className="h-4 w-4" aria-hidden />} onClick={() => void navigate("/play/setup")} data-testid="game-play-setup">
              {tr("game_play_here_setup", undefined, "Play here")}
            </Button>
          )}
        </>
      )}
      {launcher.dialogs}
    </div>
  );
}

/** Every add-on of the game: those on the PS4 (with Delete, when the helper can), then those that
 *  are not, with Install for the ones with a package here. */
function AddOnsTab({
  title: t,
  addr,
  ps4,
  phases,
  onInstall,
  onDeleted,
}: {
  title: CollectionTitle;
  addr?: string;
  ps4: boolean;
  phases: ReadonlyMap<string, InstallPhase>;
  onInstall: (path: string) => void;
  onDeleted: (contentId: string) => void;
}) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [canDelete, setCanDelete] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ ok: boolean; text: string } | null>(null);
  const { installed, missing, unknown } = addOnSections(t.addOns);
  const ask = !!addr && ps4 && installed.length > 0;
  useEffect(() => {
    if (!ask || !addr) return;
    let gone = false;
    void canUninstallAddOn(addr).then((ok) => !gone && setCanDelete(ok));
    return () => {
      gone = true;
    };
  }, [addr, ask]);

  const remove = async (a: CollectionAddOn) => {
    if (!addr || busy) return;
    const name = a.title || a.contentId;
    const yes = await confirm({
      title: tr("game_addon_delete_title", { name }),
      body: tr("game_addon_delete_body"),
      danger: true,
      confirmLabel: tr("game_addon_delete"),
    });
    if (!yes) return;
    setBusy(a.contentId);
    setNotice(null);
    logAction(`game: delete add-on ${a.contentId}`);
    const { start, finish } = useActivity.getState();
    const act = start("uninstall", name, { addr, detail: a.contentId });
    try {
      await uninstallAddOn(addr, t.titleId, a.contentId);
      finish(act, "done");
      setNotice({ ok: true, text: tr("game_addon_deleted", { name }) });
      onDeleted(a.contentId);
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setNotice({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(null);
    }
  };

  const row = (a: CollectionAddOn) => {
    const copy = addOnCopy(t.copies, a.contentId);
    const phase = copy ? (phases.get(copy.path) ?? null) : null;
    return (
      <li
        key={a.contentId}
        className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2"
      >
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm" dir="auto">
            {a.title || a.contentId}
          </span>
          <span className="block truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
            {a.contentId}
          </span>
        </span>
        <span className="flex flex-wrap items-center gap-2">
          {a.owned && <Badge tone="muted">{tr("collection_addon_here")}</Badge>}
          {busy === a.contentId ? (
            <Spinner />
          ) : phase ? (
            <PhaseLabel phase={phase} />
          ) : a.installed ? (
            canDelete && (
              <OverflowMenu
                align="right"
                ariaLabel={tr("fileops_more_name", { name: a.title || a.contentId })}
                buttonTitle={tr("fileops_more")}
                items={[
                  {
                    label: tr("game_addon_delete"),
                    icon: <Trash2 className="h-3.5 w-3.5" />,
                    onSelect: () => void remove(a),
                    destructive: true,
                    disabled: busy !== null,
                  },
                ]}
              />
            )
          ) : (
            copy &&
            addr &&
            ps4 &&
            installOffer(copy) === "yes" && (
              <Button onClick={() => onInstall(copy.path)} aria-label={tr("library_install_name", { name: copy.file })}>
                <PackagePlus className="h-4 w-4" aria-hidden />
                {tr("library_install")}
              </Button>
            )
          )}
        </span>
      </li>
    );
  };
  const section = (key: string, title: string, list: CollectionAddOn[]) =>
    list.length > 0 && (
      <section aria-label={title} className="flex flex-col gap-2" data-testid={`addons-${key}`}>
        <h3 className="text-sm font-semibold">{title}</h3>
        <ul className="flex flex-col gap-2">{list.map(row)}</ul>
      </section>
    );

  return (
    <Card title={tr("collection_addons_title")}>
      {dialog}
      <div className="flex flex-col gap-4">
        {notice && (
          <p
            role={notice.ok ? "status" : "alert"}
            className={`error-text text-sm ${notice.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}
          >
            {notice.text}
          </p>
        )}
        {t.addOns.length === 0 && <p className="text-sm text-[var(--color-muted)]">{tr("game_addons_none")}</p>}
        {addr && <PickPackage titleId={t.titleId} addr={addr} onPick={onInstall} />}
        {section("installed", tr("library_badge_on_ps4"), installed)}
        {section("missing", tr("library_badge_not_on_ps4"), missing)}
        {section("unknown", tr("collection_addon_here"), unknown)}
      </div>
    </Card>
  );
}
