/**
 * One game of the grid: its cover with what it is and how it stands on the PS4, Play in the
 * corner, its name and what is here of it, and a ⋯ menu of quick actions.
 */
import { memo } from "react";
import { useNavigate } from "react-router";
import { Check, CircleDot, Copy as CopyIcon, Download, ExternalLink, Eye, EyeOff, Info, PackageOpen, Share2, Shield, ShieldCheck } from "lucide-react";
import { CollectionCover } from "../../components/CollectionParts";
import { CoverCaption, CoverFrame, CoverTag, MetaDot } from "../../components/GameIconFrame";
import { OverflowMenu, type OverflowMenuItem } from "../../components/OverflowMenu";
import { PlayControl, type PlayState } from "../../components/PlayControl";
import { addOnCount, gameCopies, isDuplicate, sizeOf, updateFor, firmwareShortfall, type GridGame } from "../../lib/collectionView";
import { nextToInstall } from "../../lib/collection";
import { formatBytes } from "../../lib/format";
import { gamePageLink } from "../../lib/gamesTab";
import { playedFor } from "../../lib/playedFor";
import { useHiddenGamesStore } from "../../state/hiddenGames";
import { useTr } from "../../state/lang";

/** What is being done to a game right now. */
export interface GameActivity {
  phase: "building" | "queued" | "installing";
  pct: number | null;
}

/** What the cards and rows do: handed down once, so a card only re-renders when it changes. */
export interface GameActions {
  open: (g: GridGame) => void;
  install: (paths: string[]) => void;
  convert: (games: GridGame[]) => void;
  check: (games: GridGame[]) => void;
  details: (path: string) => void;
  play: (g: GridGame) => void;
  stop: (g: GridGame) => void;
  toggle: (key: string) => void;
}

const NONE: ReadonlySet<string> = new Set();

/** A game's quick actions, for its card and table row. */
export function GameQuickActions({
  game,
  actions,
  addr,
  hasCheats,
}: {
  game: GridGame;
  actions: GameActions;
  addr?: string;
  hasCheats: boolean;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const hidden = useHiddenGamesStore((st) => !!game.titleId && st.hidden.includes(game.titleId.toUpperCase()));
  const toggleHidden = useHiddenGamesStore((st) => st.toggle);
  const items: OverflowMenuItem[] = [];
  const first = game.copies[0];
  if (game.titleId) {
    items.push({ icon: <ExternalLink size={12} aria-hidden />, label: tr("game_open_page"), onSelect: () => actions.open(game) });
  } else if (first) {
    // No page without a title ID: what the package says of itself, and installing it.
    items.push({ icon: <Info size={12} aria-hidden />, label: tr("pkg_details"), onSelect: () => actions.details(first.path) });
    if (addr) items.push({ icon: <Download size={12} aria-hidden />, label: tr("library_install"), onSelect: () => actions.install([first.path]) });
  }
  if (addr && game.installed) {
    const update = updateFor(game);
    const newer = game.copies.find((c) => c.kind === "update" && c.onPs4 === "newer" && !c.extra && !c.folder);
    if (update !== null && newer)
      items.push({
        icon: <Download size={12} aria-hidden />,
        label: tr("collection.install_update", { v: update }),
        title: tr("collection.badge_update_hint", { have: game.installed.version || "?", v: update }),
        onSelect: () => actions.install([newer.path]),
      });
    const addOns = game.copies.filter((c) => c.kind === "addon" && game.installNext.includes(c.path)).map((c) => c.path);
    if (addOns.length > 0)
      items.push({ icon: <Download size={12} aria-hidden />, label: tr("collection.install_dlc", { n: addOns.length }), onSelect: () => actions.install(addOns) });
  } else if (addr && game.titleId) {
    const { paths } = nextToInstall(game, new Set(NONE));
    if (paths.length > 0)
      items.push({ icon: <Download size={12} aria-hidden />, label: tr("collection_install_next", { count: paths.length }), onSelect: () => actions.install(paths) });
  }
  if (game.copies.some((c) => c.kind === "game"))
    items.push({
      icon: <PackageOpen size={12} aria-hidden />,
      label: tr("collection.convert"),
      title: tr("mkpkg_library_game_hint"),
      onSelect: () => actions.convert([game]),
    });
  if (game.titleId && game.kind === "game" && (hasCheats || game.installed))
    items.push({ icon: <Shield size={12} aria-hidden />, label: tr("collection.cheats"), onSelect: () => void navigate(`${gamePageLink(game.titleId)}?tab=cheats`) });
  if (game.titleId && addr)
    items.push({ icon: <Share2 size={12} aria-hidden />, label: tr("share_menu"), onSelect: () => void navigate(gamePageLink(game.titleId), { state: { share: true } }) });
  const packages = game.copies.filter((c) => !c.folder).length;
  if (packages > 0)
    items.push({
      icon: <ShieldCheck size={12} aria-hidden />,
      label: packages === 1 ? tr("collection.check_copy") : tr("collection.check_copies", { n: packages }),
      title: tr("collection.check_hint"),
      onSelect: () => actions.check([game]),
    });
  // Last: leaves a title (an app, say) out of the grid, or brings it back. Kept by title ID: a
  // package that names none cannot be hidden.
  if (game.titleId)
    items.push({
      icon: hidden ? <Eye size={12} aria-hidden /> : <EyeOff size={12} aria-hidden />,
      label: hidden ? tr("games.unhide") : tr("games.hide"),
      onSelect: () => toggleHidden(game.titleId),
    });
  return <OverflowMenu items={items} ariaLabel={`${tr("more_actions")}: ${game.name}`} buttonTitle={tr("more_actions")} />;
}

/** "1 copy · 2 add-ons": copies are full copies of the game, add-ons its updates and add-ons. */
export function useCopiesLabel() {
  const tr = useTr();
  return (g: GridGame) => {
    const n = gameCopies(g).length;
    const copies = n === 1 ? tr("collection.copies_one") : tr("collection.copies_n", { n });
    const more = addOnCount(g);
    if (more === 0) return copies;
    return `${copies} · ${more === 1 ? tr("collection.addons_one") : tr("collection.addons_n", { n: more })}`;
  };
}

/** What the PS4 has of this game; nothing when it lacks it. */
function ConsoleBadge({ game, besidePlay }: { game: GridGame; /** Play is in the same corner: it says "installed", and leaves less room. */ besidePlay: boolean }) {
  const tr = useTr();
  if (!game.installed) return null;
  const update = updateFor(game);
  if (update !== null)
    return (
      <CoverTag tone="accent" title={tr("collection.badge_update_hint", { have: game.installed.version || "?", v: update })}>
        {/* Installed first: the update alone read as if the game were not on the PS4. */}
        {!besidePlay && `${tr("collection.badge_installed")} · `}
        {tr("collection.badge_update", { v: update })}
      </CoverTag>
    );
  const n = game.missingAddOns;
  return (
    <CoverTag tone="good" title={n > 0 ? tr("collection.badge_dlc_hint", { n }) : undefined}>
      {game.installed.version ? tr("collection.badge_installed_v", { v: game.installed.version }) : tr("collection.badge_installed")}
      {n > 0 ? ` · +${n}` : ""}
    </CoverTag>
  );
}

/** "Needs FW 11.00": the game asks for newer firmware than the PS4 has. */
export function FirmwareBadge({ need, have }: { need: string; have: string }) {
  const tr = useTr();
  return (
    <CoverTag tone="warn" title={tr("pkg_warn_firmware", { required: need, firmware: have })}>
      {tr("collection.fw_badge", { need })}
    </CoverTag>
  );
}

function ActivityBadge({ activity }: { activity: GameActivity }) {
  const tr = useTr();
  const pct = activity.pct === null ? "" : ` ${activity.pct}%`;
  const label =
    activity.phase === "building"
      ? tr("collection.badge_building") + pct
      : activity.phase === "queued"
        ? tr("collection.badge_queued")
        : tr("collection.badge_installing") + pct;
  return <CoverTag tone="accent">{label}</CoverTag>;
}

// Memoised: a big collection is hundreds of cards, and the screen re-renders on every keystroke
// in the search box.
export const GameCard = memo(function GameCard({
  game,
  actions,
  addr,
  firmware,
  activity,
  hasCheats,
  playSec,
  running,
  play,
  selecting,
  selected,
}: {
  game: GridGame;
  actions: GameActions;
  addr?: string;
  firmware?: string;
  /** "installing 34" and the like, or "": a string, so an equal one is no change. */
  activity: string;
  hasCheats: boolean;
  playSec?: number;
  running: boolean;
  /** Play / Close game, when it is on the PS4 and launching is turned on. */
  play?: PlayState;
  selecting: boolean;
  selected: boolean;
}) {
  const tr = useTr();
  const copiesLabel = useCopiesLabel();
  const open = () => (selecting ? actions.toggle(game.key) : actions.open(game));
  const need = game.installed ? null : firmwareShortfall(game, firmware);
  const showPlay = !!play && !selecting;
  const act = parseActivity(activity);
  const ring =
    "rounded-[var(--radius-card)] text-start focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-[var(--color-accent)]";
  return (
    <div className="group flex min-w-0 flex-col" data-testid="game-card">
      <div className="relative flex min-w-0 flex-col">
        <button
          type="button"
          onClick={open}
          className={`${ring} ${selected ? "outline-2 outline-offset-4 outline-[var(--color-accent)]" : ""}`}
          aria-label={game.name}
          aria-pressed={selecting ? selected : undefined}
        >
          <CoverFrame
            interactive
            overlay={
              <>
                {/* One row that wraps: two marks on their own corners overlapped on a phone. */}
                <div className="absolute inset-x-2 top-2 flex flex-wrap items-center gap-1">
                  {selecting && (
                    <span
                      aria-hidden
                      className={`grid size-5 place-items-center rounded-full border ${
                        selected ? "border-[var(--color-accent)] bg-[var(--color-accent-solid)] text-white" : "border-white/70 bg-black/40"
                      }`}
                    >
                      {selected && <Check size={12} strokeWidth={3} />}
                    </span>
                  )}
                  <CoverTag tone="ps4">{game.kind === "app" ? tr("games_kind_app") : "PS4"}</CoverTag>
                  {hasCheats && (
                    <CoverTag icon={<Shield size={11} aria-hidden />} title={tr("collection.cheats_hint")}>
                      {tr("collection.cheats_tag")}
                    </CoverTag>
                  )}
                  {isDuplicate(game) && (
                    <span className="ms-auto">
                      <CoverTag tone="warn" icon={<CopyIcon size={11} aria-hidden />} title={tr("collection.duplicate_hint")}>
                        {tr("collection.duplicate")}
                      </CoverTag>
                    </span>
                  )}
                </div>
                {/* Room at the end for the Play control, which sits over this corner. */}
                <div className={`absolute inset-x-2 bottom-2 flex flex-wrap items-end justify-between gap-1 ${showPlay ? "pe-11 sm:pe-[6.75rem]" : ""}`}>
                  {running ? (
                    <CoverTag tone="good" icon={<CircleDot size={11} className="animate-pulse" aria-hidden />} title={tr("installed_now_playing")}>
                      {tr("installed_badge_playing")}
                    </CoverTag>
                  ) : (
                    <ConsoleBadge game={game} besidePlay={showPlay} />
                  )}
                  {need && firmware && <FirmwareBadge need={need} have={firmware} />}
                  {act && <ActivityBadge activity={act} />}
                </div>
              </>
            }
          >
            <CollectionCover titleId={game.titleId} name={game.name} addr={game.installed ? addr : undefined} ps4Icon={game.onlyOnPs4} className="block h-full w-full" />
          </CoverFrame>
        </button>
        {showPlay && (
          // Beside the cover's button, not in it: over the cover's bottom corner, lifted with it.
          <div className="absolute bottom-[0.9375rem] end-[0.9375rem] flex transition-transform duration-200 ease-out group-hover:-translate-y-0.5 motion-reduce:transition-none motion-reduce:group-hover:translate-y-0 sm:bottom-[1.0625rem] sm:end-[1.0625rem]">
            <PlayControl state={play} title={game.name} onPlay={() => actions.play(game)} onStop={() => actions.stop(game)} />
          </div>
        )}
      </div>
      <div className="relative min-w-0">
        <button type="button" onClick={open} className={`block w-full min-w-0 ${ring}`} tabIndex={-1} aria-hidden>
          <CoverCaption
            titleEndRoom={!selecting}
            title={game.name}
            titleAttr={game.titleId ? `${game.name} · ${game.titleId}` : game.name}
            meta={
              <>
                <span className="truncate">{game.onlyOnPs4 ? tr("collection.only_on_console") : copiesLabel(game)}</span>
                <MetaDot />
                <span className="shrink-0 tabular-nums" dir="ltr">
                  {formatBytes(sizeOf(game))}
                </span>
                {!!playSec && playSec > 0 && (
                  <>
                    <MetaDot />
                    <span className="shrink-0 tabular-nums" dir="ltr" title={tr("collection.played_hint")}>
                      {playedFor(playSec)}
                    </span>
                  </>
                )}
              </>
            }
          />
        </button>
        {!selecting && (
          <div className="absolute end-0 top-0 pt-1.5">
            <GameQuickActions game={game} actions={actions} addr={addr} hasCheats={hasCheats} />
          </div>
        )}
      </div>
    </div>
  );
});

/** An activity as the string a card takes, and back. */
export function activityText(a: GameActivity | null): string {
  return a ? `${a.phase} ${a.pct ?? ""}` : "";
}

function parseActivity(s: string): GameActivity | null {
  const [phase, pct] = s.split(" ");
  if (phase !== "building" && phase !== "queued" && phase !== "installing") return null;
  return { phase, pct: pct ? Number(pct) : null };
}
