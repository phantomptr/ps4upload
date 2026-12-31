/** Clean Up for one game: the leftovers in the PS4's data folder that are this game's for certain,
 *  to pick and delete here. What can't be matched to a game stays on the Clean Up screen. */
import { useState } from "react";
import { Search, Sparkles, Square, Trash2 } from "lucide-react";
import { Link } from "react-router";
import { Button, Card } from "../../components";
import { KindSection, LeftoversProgress, LeftoversQuestion, RemovalStatus } from "../../components/LeftoverParts";
import { groupLeftovers, leftoversByGame, pickedTotal } from "../../lib/cleanup";
import { formatBytes } from "../../lib/format";
import { useLeftovers } from "../../lib/useLeftovers";
import { useTr } from "../../state/lang";
import { CardTitle } from "./CardTitle";

export function GameLeftovers({ addr, titleId }: { addr: string; titleId: string }) {
  const tr = useTr();
  const of = useLeftovers(addr);
  const { scan, items, picked, starting, running, removing } = of;
  const [ask, setAsk] = useState(false);

  const byGame = leftoversByGame(items);
  const mine = byGame.find((g) => g.titleId === titleId)?.items ?? [];
  const other = byGame.find((g) => g.titleId === null);
  const total = pickedTotal(mine, picked);
  const chosen = mine.filter((i) => picked.has(i.path));
  const looked = scan !== null && !running && scan.state !== "failed";

  return (
    <div className="grid min-w-0 gap-4" data-testid="game-leftovers">
      <Card>
        <CardTitle icon={Sparkles}>{tr("nav_cleanup")}</CardTitle>
        <p className="mt-2 mb-3 text-xs text-[var(--color-muted)]">{tr("cleanup_game_intro")}</p>
        <div className="flex flex-wrap items-center gap-2">
          {running ? (
            <Button size="sm" leftIcon={<Square size={13} aria-hidden />} onClick={() => void of.stop()}>
              {tr("du_stop")}
            </Button>
          ) : (
            <Button size="sm" leftIcon={<Search size={13} aria-hidden />} loading={starting} disabled={starting || removing} onClick={() => void of.look()}>
              {tr(scan ? "cleanup_look_again" : "cleanup_look")}
            </Button>
          )}
          {total.count > 0 && (
            <Button size="sm" variant="danger" leftIcon={<Trash2 size={13} aria-hidden />} disabled={running || removing} onClick={() => setAsk(true)}>
              {tr("cleanup_delete_picked", { n: total.count, size: formatBytes(total.bytes) })}
            </Button>
          )}
        </div>
        <LeftoversProgress of={of} />
        {looked && mine.length === 0 && !of.removal && (
          <p role="status" className="mt-3 text-sm">
            {tr("cleanup_game_none")}
          </p>
        )}
        {looked && other && (
          <p className="mt-3 text-xs text-[var(--color-muted)]">
            {tr("cleanup_game_other", { n: other.items.length, size: formatBytes(other.bytes) })}{" "}
            <Link to="/cleanup" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
              {tr("nav_cleanup")}
            </Link>
          </p>
        )}
        {of.removal && (
          <div className="mt-3">
            <RemovalStatus of={of} />
          </div>
        )}
      </Card>
      {groupLeftovers(mine).map((g) => (
        <KindSection key={g.kind} kind={g.kind} items={g.items} bytes={g.bytes} of={of} />
      ))}
      {ask && (
        <LeftoversQuestion
          items={chosen}
          onClose={() => setAsk(false)}
          onYes={() => {
            setAsk(false);
            void of.remove(chosen);
          }}
        />
      )}
    </div>
  );
}
