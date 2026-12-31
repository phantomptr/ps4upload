import { useEffect, useMemo, useRef, useState } from "react";
import { useSearchParams } from "react-router";
import { Loader2, Search, Sparkles, Square, Trash2, Wand2 } from "lucide-react";
import { listGames } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { EmptyState, SegmentedControl } from "../components";
import { GameUpdates } from "../components/GameUpdates";
import { SpacePlanner } from "../components/SpacePlanner";
import { NotPlayedCard } from "../components/NotPlayedCard";
import { HeldSpaceCard } from "../components/HeldSpaceCard";
import { GameSection, KindSection, LeftoversProgress, LeftoversQuestion, RemovalStatus } from "../components/LeftoverParts";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { groupLeftovers, leftoversByGame, pickedTotal } from "../lib/cleanup";
import { formatBytes } from "../lib/format";
import { useLeftovers } from "../lib/useLeftovers";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export default function Cleanup() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      {ps4 ? (
        <>
          <Leftovers key={ps4.addr} addr={ps4.addr} />
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
        </>
      ) : (
        <>
          <PageHeader title={tr("nav_cleanup")} description={tr("cleanup_intro")} />
          <NeedConsole />
        </>
      )}
    </div>
  );
}

function Leftovers({ addr }: { addr: string }) {
  const tr = useTr();
  const of = useLeftovers(addr);
  const { scan, items, picked, error, starting, running, removing, removal } = of;
  const [ask, setAsk] = useState(false);
  const [byGame, setByGame] = useState(false);

  // Looked for with the leftovers: the updates of installed games.
  const [looks, setLooks] = useState(0);
  const [updates, setUpdates] = useState(0);
  // Make room (?plan=1, with the size a refused install needs in `need`).
  const [params, setParams] = useSearchParams();
  const planning = params.get("plan") === "1";
  const need = Number(params.get("need") ?? "") || 0;
  const plan = (on: boolean) =>
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("need");
        if (on) q.set("plan", "1");
        else q.delete("plan");
        return q;
      },
      { replace: true },
    );

  const look = async () => {
    setUpdates(0);
    setLooks((n) => n + 1);
    await of.look();
  };

  // A plan needs the list: opened without one, it is read.
  const lookRef = useRef(look);
  useEffect(() => {
    lookRef.current = look;
  });
  const scanned = scan !== null;
  useEffect(() => {
    if (planning && !scanned) void lookRef.current();
  }, [planning, scanned]);

  const groups = useMemo(() => groupLeftovers(items), [items]);
  const total = pickedTotal(items, picked);
  const chosen = items.filter((i) => picked.has(i.path));
  // The games' names, for the list by game; without them it says their title IDs.
  const [names, setNames] = useState<ReadonlyMap<string, string> | null>(null);
  useEffect(() => {
    if (!byGame || names) return;
    let gone = false;
    listGames(addr).then(
      (g) => !gone && setNames(new Map(g.filter((x) => x.name).map((x) => [x.titleId, x.name]))),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [byGame, names, addr]);
  const done = scan && !running && scan.state !== "failed";

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title={tr("nav_cleanup")}
        description={tr("cleanup_intro")}
        right={
          running ? (
            <Button onClick={() => void of.stop()}>
              <Square className="h-4 w-4" aria-hidden />
              {tr("du_stop")}
            </Button>
          ) : (
            <div className="flex flex-wrap items-center gap-2">
              {!planning && (
                <Button onClick={() => plan(true)} disabled={removing}>
                  <Wand2 className="h-4 w-4" aria-hidden />
                  {tr("cleanup_plan_open")}
                </Button>
              )}
              <Button variant="primary" onClick={() => void look()} disabled={starting || removing}>
                {starting ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Search className="h-4 w-4" aria-hidden />}
                {tr(scan ? "cleanup_look_again" : "cleanup_look")}
              </Button>
            </div>
          )
        }
      />
      {planning ? (
        <SpacePlanner
          addr={addr}
          leftovers={scan && !running ? items : null}
          neededBytes={need}
          onClose={() => plan(false)}
          onRan={() => void look()}
        />
      ) : (
        <NotPlayedCard addr={addr} />
      )}
      <Card>
        {total.count > 0 && (
          <div className="mb-3 flex flex-wrap items-center gap-2">
            <Button variant="danger" disabled={running || removing} onClick={() => setAsk(true)}>
              <Trash2 className="h-4 w-4" aria-hidden />
              {tr("cleanup_delete_picked", { n: total.count, size: formatBytes(total.bytes) })}
            </Button>
          </div>
        )}
        <p className="text-xs text-[var(--color-muted)]">{tr("cleanup_hint")} {tr("cleanup_hint_more")}</p>
        <LeftoversProgress of={{ ...of, look }} />
      </Card>

      {removal && (
        <Card>
          <RemovalStatus of={of} />
        </Card>
      )}

      {done && groups.length === 0 && updates === 0 && <EmptyState icon={Sparkles} title={tr("cleanup_nothing")} />}
      {!scan && !error && <EmptyState icon={Search} title={tr("cleanup_before", { button: tr("cleanup_look") })} />}

      <GameUpdates addr={addr} look={looks} onFound={setUpdates} />

      <HeldSpaceCard addr={addr} />

      {groups.length > 0 && (
        <SegmentedControl
          ariaLabel={tr("cleanup_group_by")}
          className="self-start"
          segments={[
            { value: "kind", label: tr("cleanup_by_kind") },
            { value: "game", label: tr("saves_layout_by_game") },
          ]}
          value={byGame ? "game" : "kind"}
          onChange={(v) => setByGame(v === "game")}
        />
      )}
      {byGame
        ? leftoversByGame(items).map((g) => <GameSection key={g.titleId ?? ""} group={g} name={g.titleId ? names?.get(g.titleId) : undefined} of={of} />)
        : groups.map((g) => <KindSection key={g.kind} kind={g.kind} items={g.items} bytes={g.bytes} of={of} />)}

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
