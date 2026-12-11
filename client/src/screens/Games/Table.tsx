/** The games as a table: one row per game; a row opens the game's page. */
import { PlayControl, type PlayState } from "../../components/PlayControl";
import { addOnCount, addedAt, firmwareShortfall, gameCopies, isDuplicate, sizeOf, type GridGame } from "../../lib/collectionView";
import { formatBytes } from "../../lib/format";
import { useFormatDate } from "../../lib/formatDate";
import { playedFor } from "../../lib/playedFor";
import { useTr } from "../../state/lang";
import { GameQuickActions, type GameActions } from "./Card";

export function GamesTable({
  games,
  actions,
  addr,
  firmware,
  cheatIds,
  playSec,
  selecting,
  selected,
  playOf,
}: {
  games: GridGame[];
  actions: GameActions;
  addr?: string;
  firmware?: string;
  cheatIds: ReadonlySet<string> | null;
  playSec: (titleId: string) => number | undefined;
  selecting: boolean;
  selected: ReadonlySet<string>;
  playOf: (g: GridGame) => PlayState | undefined;
}) {
  const tr = useTr();
  const date = useFormatDate();
  const anyPlay = !selecting && games.some((g) => playOf(g) !== undefined);
  const head = "px-3 py-2 text-start font-medium";
  const right = "px-3 py-2 text-end font-medium";
  return (
    <div className="overflow-x-auto rounded-[var(--radius-card)] border border-[var(--glass-edge)]" data-testid="collection-table">
      <table className="w-full text-sm">
        <thead className="bg-[var(--color-surface-raised)] text-xs text-[var(--color-muted)]">
          <tr>
            {selecting && <th className={head} aria-label={tr("collection.select")} />}
            {anyPlay && <th className={head} aria-label={tr("game_play")} />}
            <th className={head}>{tr("collection.col.title")}</th>
            <th className={head}>{tr("collection.col.id")}</th>
            <th className={head}>{tr("collection_col_on_ps4")}</th>
            <th className={right}>{tr("collection.col.copies")}</th>
            <th className={right}>{tr("collection.col.addons")}</th>
            <th className={right}>{tr("collection.col.size")}</th>
            <th className={right}>{tr("collection.col.played")}</th>
            <th className={head}>{tr("collection.col.added")}</th>
            <th aria-label={tr("more_actions")} />
          </tr>
        </thead>
        <tbody className="divide-y divide-[var(--color-border)]">
          {games.map((g) => {
            const open = () => (selecting ? actions.toggle(g.key) : actions.open(g));
            const need = g.installed ? null : firmwareShortfall(g, firmware);
            const play = playOf(g);
            const added = addedAt(g);
            const seconds = playSec(g.titleId) ?? 0;
            return (
              <tr key={g.key} className="cursor-pointer hover:bg-[var(--color-surface-3)]" onClick={open}>
                {selecting && (
                  <td className="px-3 py-2">
                    <input
                      type="checkbox"
                      aria-label={g.name}
                      className="h-4 w-4 accent-[var(--color-accent)]"
                      checked={selected.has(g.key)}
                      onChange={() => actions.toggle(g.key)}
                      onClick={(e) => e.stopPropagation()}
                    />
                  </td>
                )}
                {anyPlay && (
                  <td className="px-3 py-2">
                    {play && <PlayControl variant="row" state={play} title={g.name} onPlay={() => actions.play(g)} onStop={() => actions.stop(g)} />}
                  </td>
                )}
                <td className="max-w-[18rem] px-3 py-2">
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      open();
                    }}
                    className="max-w-full truncate text-start font-medium hover:underline"
                    title={g.name}
                  >
                    {g.name}
                  </button>
                  {need && <span className="ms-2 text-xs text-[var(--color-warn)]">{tr("collection.fw_badge", { need })}</span>}
                </td>
                <td className="px-3 py-2 font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                  {g.titleId}
                </td>
                <td className="px-3 py-2 text-xs" dir="ltr">
                  {g.installed ? g.installed.version || tr("collection.badge_installed") : "—"}
                </td>
                <td className={`px-3 py-2 text-end tabular-nums ${isDuplicate(g) ? "font-semibold text-[var(--color-warn)]" : ""}`}>{gameCopies(g).length}</td>
                <td className="px-3 py-2 text-end tabular-nums">{addOnCount(g)}</td>
                <td className="whitespace-nowrap px-3 py-2 text-end tabular-nums" dir="ltr">
                  {formatBytes(sizeOf(g))}
                </td>
                <td className="whitespace-nowrap px-3 py-2 text-end tabular-nums" dir="ltr">
                  {seconds > 0 ? playedFor(seconds) : "—"}
                </td>
                <td className="whitespace-nowrap px-3 py-2 text-xs text-[var(--color-muted)]">{added ? date(added, "date") : "—"}</td>
                {/* The row opens the game on click; the menu's own clicks and keys stay in it. */}
                <td className="px-2 py-1 text-end" onClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()}>
                  {!selecting && <GameQuickActions game={g} actions={actions} addr={addr} hasCheats={!!cheatIds?.has(g.titleId)} />}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
