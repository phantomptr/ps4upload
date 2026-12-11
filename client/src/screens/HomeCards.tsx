/** Home's cards about the PS4's state: low space, the games installed last, and a health summary. */
import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { CheckCircle2, Gamepad2, TriangleAlert, XCircle } from "lucide-react";
import { gameIconUrl, listGames, type Game, type Volume } from "../api/engine";
import { Callout, Card, ErrorCard, Spinner } from "../components";
import { driveRows, lowOnSpace } from "../lib/drives";
import { formatBytes } from "../lib/format";
import { healthChecks, type HealthCheck } from "../lib/hardware";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { LOW_SPACE_BYTES, NEARLY_FULL_PCT } from "../lib/drives";
import { useTr } from "../state/lang";

const linkClass = "text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline";

/** How many recent games Home shows. */
const RECENT_GAMES = 6;

/** The internal storage is almost full: where to make room. */
export function LowSpaceCard({ volumes }: { volumes: Volume[] }) {
  const tr = useTr();
  const rows = driveRows(volumes);
  if (!lowOnSpace(rows)) return null;
  const internal = rows.find((r) => r.kind === "internal");
  return (
    <Callout
      tone="warn"
      className="lg:col-span-2"
      title={tr("home_low_space_title")}
      action={
        <span className="flex flex-wrap gap-x-4 gap-y-1">
          <Link to="/cleanup" className={linkClass}>
            {tr("nav_cleanup")}
          </Link>
          <Link to="/files?view=space" className={linkClass}>
            {tr("nav_disk_usage")}
          </Link>
          <Link to="/games" className={linkClass}>
            {tr("nav_games")}
          </Link>
        </span>
      }
    >
      {tr("home_low_space_body", { free: formatBytes(internal?.free ?? 0) })}
    </Callout>
  );
}

/** The games and apps installed last (the engine lists the newest install first). */
export function RecentGames({ addr }: { addr: string }) {
  const tr = useTr();
  const [games, setGames] = useState<Game[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const load = useCallback(async () => {
    setError(null);
    try {
      setGames(await listGames(addr, false, { quiet: true }));
    } catch (e) {
      setError(e);
    }
  }, [addr]);
  useEffect(() => {
    void load();
  }, [load]);
  return (
    <Card
      title={tr("home_recent_games")}
      actions={
        <Link to="/games" className={linkClass}>
          {tr("home_see_all")}
        </Link>
      }
    >
      {error ? (
        <ErrorCard error={error} onRetry={() => void load()} />
      ) : !games ? (
        <div aria-busy="true" className="flex justify-center py-4">
          <Spinner />
        </div>
      ) : games.length === 0 ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("home_no_games")}</p>
      ) : (
        <ul className="grid grid-cols-3 gap-3 sm:grid-cols-6 lg:grid-cols-3 xl:grid-cols-6" data-testid="recent-games">
          {games.slice(0, RECENT_GAMES).map((g) => (
            <li key={g.titleId} className="flex min-w-0 flex-col items-center gap-1 text-center">
              <GameIcon addr={addr} game={g} />
              <span className="w-full truncate text-xs" dir="auto" title={g.name}>
                {g.name}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function GameIcon({ addr, game }: { addr: string; game: Game }) {
  const [failed, setFailed] = useState(false);
  if (failed)
    return (
      <span className="grid aspect-square w-full place-items-center rounded-[var(--radius-field)] bg-[var(--color-surface-2)]">
        <Gamepad2 className="h-6 w-6 text-[var(--color-muted)]" aria-hidden />
      </span>
    );
  return (
    <img
      src={gameIconUrl(addr, game.titleId)}
      alt=""
      loading="lazy"
      className="aspect-square w-full rounded-[var(--radius-field)] object-cover"
      onError={() => setFailed(true)}
    />
  );
}

/** The health checks Hardware lists, in short: all is well, or what needs a look. */
export function HealthCard({
  addr,
  helper,
  engineVersion,
  volumes,
}: {
  addr: string;
  helper: { up: boolean; needsPairing: boolean; version?: string } | null;
  engineVersion?: string;
  volumes: Volume[] | null;
}) {
  const tr = useTr();
  const savedPort = usePayloadsStore((s) => s.ports[addr] ?? null);
  const internal = volumes ? driveRows(volumes).find((r) => r.kind === "internal") : undefined;
  const checks = healthChecks({
    helper,
    engineVersion,
    internalFree: internal && internal.total > 0 ? internal.free : null,
    lowSpaceBytes: LOW_SPACE_BYTES,
    internalUsedPct: internal?.usedPct,
    nearlyFullPct: NEARLY_FULL_PCT,
    goldhen: null,
    savedPort,
    defaultPort: ELF_LOADER_PORT,
  }).filter((c) => c.id !== "goldhen" && c.id !== "loader_port");
  const problems = checks.filter((c) => c.tone === "warn" || c.tone === "bad");
  const known = checks.some((c) => c.tone !== "idle");
  return (
    <Card
      title={tr("home_health_title")}
      actions={
        <Link to="/console" className={linkClass}>
          {tr("home_health_open")}
        </Link>
      }
    >
      {!known ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("health_helper_unknown")}</p>
      ) : problems.length === 0 ? (
        <p className="flex items-center gap-2 text-sm" data-testid="home-health-ok">
          <CheckCircle2 className="h-5 w-5 text-[var(--color-good)]" aria-hidden />
          {tr("home_health_ok")}
        </p>
      ) : (
        <ul className="flex flex-col gap-2" data-testid="home-health-problems">
          {problems.map((c) => (
            <Problem key={c.id} check={c} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function Problem({ check }: { check: HealthCheck }) {
  const tr = useTr();
  const Icon = check.tone === "bad" ? XCircle : TriangleAlert;
  return (
    <li className="flex gap-2 text-sm">
      <Icon
        className={`mt-0.5 h-4 w-4 shrink-0 ${check.tone === "bad" ? "text-[var(--color-bad)]" : "text-[var(--color-warn)]"}`}
        aria-hidden
      />
      <span>
        {tr(check.key, check.params)}
        {check.fixTo && (
          <>
            {" "}
            <Link to={check.fixTo} className={linkClass}>
              {tr("hw_fix_open")}
            </Link>
          </>
        )}
      </span>
    </li>
  );
}
