/**
 * A game's page in the Collection: its cover, what the PS4 has of it, the next step (install the
 * newest of what you have, make one package of the game and its update), every copy on this
 * computer with its status and actions, and its extra copies. Its updates and add-ons have a tab
 * each, which follow an install from the list to "on the PS4".
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router";
import {
  ArrowLeft,
  Copy,
  Info,
  LayoutDashboard,
  Loader2,
  MonitorPlay,
  PackageCheck,
  PackagePlus,
  PencilLine,
  Play,
  Images,
  Puzzle,
  RefreshCw,
  Save,
  Share2,
  Sparkles,
  Square,
  Trash2,
} from "lucide-react";
import { canUninstallAddOn, uninstallAddOn } from "../api/addonUninstall";
import { getCollectionTitle, type CollectionAddOn, type CollectionCopy, type CollectionTitle } from "../api/collection";
import { listGames } from "../api/engine";
import { Button, ErrorCard, OverflowMenu, Spinner, Tabs, tabId, useConfirm } from "../components";
import { Card, PageHeader } from "../components/Card";
import { Badge } from "../components/Badge";
import { CollectionCover, ExtrasDialog } from "../components/CollectionParts";
import { ConsoleLine } from "../components/NeedConsole";
import { PackageDetailsDialog } from "../components/PackageDetailsDialog";
import { PreflightDialog } from "../components/PreflightDialog";
import { RenameDialog } from "../components/RenameDialog";
import { logAction } from "../lib/appLog";
import { extraKey, nextToInstall, stateBadge } from "../lib/collection";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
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
} from "../lib/gameTabs";
import { gamesTabLink } from "../lib/gamesTab";
import { isBusy } from "../lib/install";
import { installOffer, kindKey, libraryBadge } from "../lib/library";
import { useGameLaunch } from "../lib/useGameLaunch";
import { makePackageLink, packageLinkFor } from "../lib/packageBuild";
import { errorWords, useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { useShowLaunch } from "../state/experimental";
import { useTr } from "../state/lang";
import { useRpPairing } from "../state/rpPairing";
import { useSelectedConsole } from "../state/selectedConsole";
import { useRunningGame } from "./Play/game/runningGame";
import { useStreamLaunch } from "./Play/game/streamLaunch";
import { SharePanel } from "./Share/SharePanel";

const linkClass = "font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline";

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

  const back = (
    <Link to={gamesTabLink("collection")} className={`${linkClass} -mb-2 inline-flex items-center gap-1 text-sm`}>
      <ArrowLeft className="h-4 w-4 rtl:rotate-180" aria-hidden />
      {tr("collection_back")}
    </Link>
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
  const [pending, setPending] = useState<string[] | null>(null);
  const [added, setAdded] = useState(0);
  const [details, setDetails] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ paths: string[]; held: number } | null>(null);
  const [extras, setExtras] = useState(false);
  const [sharing, setSharing] = useState(false);
  // Other saved PS4s this game's packages also go to (the selected one always does).
  const consoles = useConsolesStore((s) => s.consoles);
  const others = consoles.filter((c) => c.addr !== addr);
  const [alsoOn, setAlsoOn] = useState<string[]>([]);

  const [params, setParams] = useSearchParams();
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
    updates: tr("game_tab_updates"),
    addons: tr("collection_addons_title"),
  };
  const tabIcons = { overview: LayoutDashboard, updates: RefreshCw, addons: Puzzle };
  const tabCounts: Record<GameTab, number> = { overview: 0, updates: updates.length, addons: t.addOns.length };
  const onDeleted = (contentId: string) => {
    setDeleted((d) => ({ of: loadedTitle, ids: new Set([...(d?.of === loadedTitle ? d.ids : []), contentId]) }));
    if (!addr) return;
    // The PS4's list again, for this page and the Games screen.
    void listGames(addr, true)
      .then(() => useInstallQueue.setState((s) => ({ gamesChanged: s.gamesChanged + 1 })))
      .catch(() => undefined);
  };

  const next = nextToInstall(t, active);
  const badge = stateBadge(t);
  const byPath = new Map(t.copies.map((c) => [c.path, c]));
  const extraCount = t.copies.filter((c) => c.extra).length;

  const copyRow = (c: CollectionCopy) => (
    <CopyRow
      key={c.path}
      copy={c}
      installedVersion={t.installed?.version ?? ""}
      canInstall={!!addr && ps4}
      phase={phases.get(c.path) ?? null}
      makeLink={packageLinkFor(c, t.copies)}
      onInstall={() => setPending([c.path])}
      onDetails={() => setDetails(c.path)}
    />
  );

  const askRename = () => {
    const listed = new Set(
      items.filter((i) => i.source === "computer" && (i.state === "waiting" || isBusy(i))).map((i) => i.path),
    );
    const all = t.copies.map((c) => c.path);
    const paths = all.filter((p) => !listed.has(p));
    setRenaming({ paths, held: all.length - paths.length });
  };

  return (
    <>
      <section className="elev-1 flex flex-wrap items-center gap-6 rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-5" data-testid="game-hero">
        <div className="shrink-0 rounded-[var(--radius-card)] border border-[var(--glass-edge)] p-1.5">
          <CollectionCover
            titleId={t.titleId}
            name={t.name}
            addr={t.installed ? addr : undefined}
            className="w-36 shrink-0 rounded-[var(--radius-field)]"
          />
        </div>
        <div className="min-w-0 flex-1">
          <PageHeader title={t.name} icon={null} compact />
          <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
            <span className="chip min-h-8 px-3 font-mono text-xs" dir="ltr">
              {t.titleId}
            </span>
            <Link to={`/captures?game=${encodeURIComponent(t.name)}`} className="chip min-h-8 gap-1.5 px-3 text-xs">
              <Images className="h-3.5 w-3.5" aria-hidden />
              {tr("nav_captures")}
            </Link>
            {addr && (
              <>
                <Link to={`/saves?game=${encodeURIComponent(t.titleId)}`} className="chip min-h-8 gap-1.5 px-3 text-xs">
                  <Save className="h-3.5 w-3.5" aria-hidden />
                  {tr("nav_saves")}
                </Link>
                <Link to={`/cheats?game=${encodeURIComponent(t.titleId)}`} className="chip min-h-8 gap-1.5 px-3 text-xs">
                  <Sparkles className="h-3.5 w-3.5" aria-hidden />
                  {tr("nav_cheats")}
                </Link>
              </>
            )}
            {addr && (
              <button type="button" className="chip min-h-8 gap-1.5 px-3 text-xs" onClick={() => setSharing(true)} data-testid="game-share">
                <Share2 className="h-3.5 w-3.5" aria-hidden />
                {tr("share_with_friend")}
              </button>
            )}
            {badge && <Badge tone={badge.tone}>{tr(badge.key, badge.params)}</Badge>}
          </div>
          <p className="mt-3 text-sm text-[var(--color-muted)]">
            {t.installed
              ? tr("game_summary_installed", { name: name || tr("ps4_default_name"), version: t.installed.version })
              : // Only when its games were read: a PS4 that does not answer says nothing.
                ps4
                ? tr("game_summary_not_installed", { name: name || tr("ps4_default_name") })
                : null}
          </p>
          {addr && <ConsoleLine name={name} addr={addr} />}
          {addr && t.installed && <GamePlay addr={addr} titleId={t.titleId} name={t.name} />}
        </div>
      </section>

      {added > 0 && (
        <p role="status" className="rounded-[var(--radius-field)] bg-[var(--color-good-soft)] px-4 py-3 text-sm text-[var(--color-good)]">
          {tr("library_added", { count: added })}{" "}
          <Link to="/install" className="font-medium underline underline-offset-2">
            {tr("library_see_install")}
          </Link>
        </p>
      )}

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
      {tab === "overview" && (
      <>
      <Card title={tr("collection_on_ps4_title")}>
        {!addr ? (
          <p className="text-sm text-[var(--color-muted)]">
            {tr("collection_no_ps4")}{" "}
            <Link to="/connection" className={linkClass}>
              {tr("open_connection")}
            </Link>
          </p>
        ) : !ps4 ? (
          <p role="alert" className="text-sm text-[var(--color-warn)]">
            {tr("collection_ps4_error", { error: ps4Error ?? "" })}
          </p>
        ) : t.installed ? (
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
            <dt className="text-[var(--color-muted)]">{tr("games_version")}</dt>
            <dd>{t.installed.version || "—"}</dd>
            <dt className="text-[var(--color-muted)]">{tr("games_location")}</dt>
            <dd>
              {tr(t.installed.location === "extended" ? "games_location_extended" : "games_location_internal")}
            </dd>
            <dt className="text-[var(--color-muted)]">{tr("games_size")}</dt>
            <dd>{formatBytes(t.installed.size)}</dd>
            <dt className="text-[var(--color-muted)]">{tr("collection_addons_title")}</dt>
            <dd>{t.installed.addOns}</dd>
          </dl>
        ) : (
          <p className="text-sm text-[var(--color-muted)]">{tr("collection_not_on_ps4")}</p>
        )}
      </Card>

      <Card title={tr("collection_next_title")}>
        <div className="flex flex-col gap-3 text-sm">
          {addr && ps4 && next.paths.length > 0 ? (
            <>
              <p>{tr("collection_next_install", { count: next.paths.length, size: formatBytes(next.size) })}</p>
              <ul className="flex flex-col gap-1">
                {next.paths.map((p) => {
                  const c = byPath.get(p);
                  return (
                    <li key={p} className="truncate text-xs text-[var(--color-muted)]" dir="ltr" title={p}>
                      {c ? `${tr(kindKey(c.kind))} ${c.version} · ${c.file}` : p}
                    </li>
                  );
                })}
              </ul>
              {others.length > 0 && (
                <div className="flex flex-col gap-1.5">
                  <span className="text-xs font-medium">{tr("collection_also_on")}</span>
                  <div role="group" aria-label={tr("collection_also_on")} className="flex flex-wrap gap-2" data-testid="also-on">
                    {others.map((c) => (
                      <button
                        key={c.addr}
                        type="button"
                        aria-pressed={alsoOn.includes(c.addr)}
                        onClick={() => setAlsoOn((a) => (a.includes(c.addr) ? a.filter((x) => x !== c.addr) : [...a, c.addr]))}
                        className="chip min-h-8 px-3 text-xs"
                      >
                        {c.name || c.addr}
                      </button>
                    ))}
                  </div>
                </div>
              )}
              <div>
                <Button variant="primary" onClick={() => setPending(next.paths)}>
                  <PackagePlus className="h-4 w-4" aria-hidden />
                  {tr("collection_install_next", { count: next.paths.length })}
                </Button>
              </div>
            </>
          ) : (
            <p className="text-[var(--color-muted)]">
              {tr(
                t.state === "needs_game"
                  ? "collection_next_needs_game"
                  : t.copies.length === 0
                    ? "collection_next_no_copies"
                    : addr && ps4
                      ? "collection_next_nothing"
                      : "collection_next_no_ps4",
              )}
            </p>
          )}
          {t.merge && (
            <div className="flex flex-col gap-2 border-t border-[var(--color-border)] pt-3">
              <p>{tr("collection_merge_hint", { version: t.merge.version })}</p>
              <div>
                <Button onClick={() => void navigate(makePackageLink(t.merge!.game, t.merge!.update))}>
                  <PackageCheck className="h-4 w-4" aria-hidden />
                  {tr("collection_merge_button")}
                </Button>
              </div>
            </div>
          )}
        </div>
      </Card>

      <Card
        title={tr("collection_copies_title", { count: t.copies.length })}
        actions={
          t.copies.length > 0 && (
            <>
              <Button onClick={askRename} title={tr("rename_button_hint")}>
                <PencilLine className="h-4 w-4" aria-hidden />
                {tr("rename_button")}
              </Button>
              {extraCount > 0 && (
                <Button onClick={() => setExtras(true)}>
                  <Copy className="h-4 w-4" aria-hidden />
                  {tr("collection_extras_button")}
                </Button>
              )}
            </>
          )
        }
      >
        {t.copies.length === 0 ? (
          <p className="text-sm text-[var(--color-muted)]">{tr("collection_no_copies")}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {t.copies.map(copyRow)}
          </ul>
        )}
      </Card>

      </>
      )}
      {tab === "updates" && (
        <Card title={tr("game_tab_updates")}>
          {updates.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">{tr("game_updates_none")}</p>
          ) : (
            <ul className="flex flex-col gap-2">{updates.map(copyRow)}</ul>
          )}
        </Card>
      )}
      {tab === "addons" && (
        <AddOnsTab
          title={t}
          addr={addr}
          ps4={ps4}
          phases={phases}
          onInstall={(path) => setPending([path])}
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
      {extras && <ExtrasDialog titleId={t.titleId} onClose={() => setExtras(false)} onRemoved={() => void reload()} />}
      {pending && addr && (
        <PreflightDialog
          key={pending.join("\n")}
          addr={addr}
          paths={pending}
          onAdd={(paths) => {
            if (!paths.length) return;
            add(addr, "computer", paths);
            // The same packages for each other PS4 picked; each runs on its own list.
            for (const other of alsoOn) add(other, "computer", paths);
            logAction(`collection: ${paths.length} package(s) of ${t.titleId} to ${1 + alsoOn.length} install list(s)`);
            setAdded(paths.length);
          }}
          onClose={() => setPending(null)}
        />
      )}
    </>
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
    <div className="mt-4 flex flex-wrap gap-2" data-testid="game-play">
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

/** A package's install on its way: waiting for its turn, or installing. */
function PhaseLabel({ phase }: { phase: "waiting" | "installing" }) {
  const tr = useTr();
  return (
    <span role="status" className="inline-flex items-center gap-1.5 self-center text-xs text-[var(--color-muted)]">
      {phase === "installing" && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
      {tr(phase === "installing" ? "install_state_installing" : "install_state_waiting")}
    </span>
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
        {section("installed", tr("library_badge_on_ps4"), installed)}
        {section("missing", tr("library_badge_not_on_ps4"), missing)}
        {section("unknown", tr("collection_addon_here"), unknown)}
      </div>
    </Card>
  );
}

function CopyRow({
  copy: c,
  installedVersion,
  canInstall,
  phase,
  makeLink,
  onInstall,
  onDetails,
}: {
  copy: CollectionCopy;
  installedVersion: string;
  canInstall: boolean;
  phase: InstallPhase;
  makeLink: string | null;
  onInstall: () => void;
  onDetails: () => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const badge = libraryBadge(c, installedVersion);
  const offer = installOffer(c);
  const extra = extraKey(c);
  const facts = [
    tr(kindKey(c.kind)),
    c.version ? tr("library_version", { version: c.version }) : "",
    c.size > 0 ? formatBytes(c.size) : "",
  ].filter(Boolean);
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2">
      <div className="min-w-0 flex-[1_1_12rem]">
        <p className="truncate text-sm" dir="auto" title={c.path}>
          {c.file}
        </p>
        <p className="text-xs text-[var(--color-muted)]">{facts.join(" · ")}</p>
        <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={c.place}>
          {c.place}
        </p>
        <p className="mt-1 flex flex-wrap gap-1">
          {c.newest && c.kind !== "other" && <Badge tone="muted">{tr("collection_newest")}</Badge>}
          {badge && <Badge tone={badge.tone}>{tr(badge.key, badge.params)}</Badge>}
          {extra && <Badge tone="warn">{tr(extra)}</Badge>}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button variant="ghost" onClick={onDetails} aria-label={tr("pkg_details_name", { name: c.file })} title={tr("pkg_details_name", { name: c.file })}>
          <Info className="h-4 w-4" aria-hidden />
          {tr("pkg_details")}
        </Button>
        {makeLink && (
          <Button variant="ghost" onClick={() => void navigate(makeLink)} aria-label={tr("mkpkg_library_name", { name: c.file })}>
            <PackageCheck className="h-4 w-4" aria-hidden />
            {tr("nav_make_package")}
          </Button>
        )}
        {canInstall &&
          offer === "yes" &&
          (phase ? (
            <PhaseLabel phase={phase} />
          ) : (
            <Button onClick={onInstall} aria-label={tr("library_install_name", { name: c.file })}>
              <PackagePlus className="h-4 w-4" aria-hidden />
              {tr("library_install")}
            </Button>
          ))}
      </div>
    </li>
  );
}
