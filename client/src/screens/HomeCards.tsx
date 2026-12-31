/** Home's cards about the PS4's state: low space, the games installed last, and a health summary. */
import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useNavigate } from "react-router";
import { Bell, CheckCircle2, ChevronLeft, ChevronRight, FolderOpen, Gamepad2, Network, Plus, TriangleAlert, XCircle } from "lucide-react";
import { gameIconUrl, listGames, listSources, type Game, type Source, type Volume } from "../api/engine";
import { Button, Callout, Card, ErrorCard, Spinner } from "../components";
import { cloudName, isCloud } from "../lib/cloudDrives";
import { driveRows, lowOnSpace } from "../lib/drives";
import { formatBytes } from "../lib/format";
import { healthChecks, type HealthCheck } from "../lib/hardware";
import { ELF_LOADER_PORT, usePayloadsStore } from "../lib/payloads";
import { LOW_SPACE_BYTES, NEARLY_FULL_PCT } from "../lib/drives";
import { gamePageLink } from "../lib/gamesTab";
import { notificationText } from "../layout/notificationList";
import { useNotifications } from "../state/notifications";
import { useTr } from "../state/lang";

const linkClass = "text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline";

/** How many recent games Home shows. */
const RECENT_GAMES = 12;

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
        <GameRow addr={addr} games={games.slice(0, RECENT_GAMES)} />
      )}
    </Card>
  );
}

/** Whether a sideways-scrolling row has more before and after what shows. `scrollLeft` counts from
 *  the start edge (negative in a right-to-left layout); a pixel of slack for scaled displays. */
export function rowEdges(scrollLeft: number, scrollWidth: number, clientWidth: number): { prev: boolean; next: boolean } {
  const from = Math.abs(scrollLeft);
  return { prev: from > 1, next: from + clientWidth < scrollWidth - 1 };
}

/** One row of games, about the size of the PS4's own home screen, scrolling sideways when more
 *  than fit; arrows for a mouse (touch swipes the row). Each opens its page. */
function GameRow({ addr, games }: { addr: string; games: Game[] }) {
  const tr = useTr();
  const row = useRef<HTMLUListElement>(null);
  const [edges, setEdges] = useState({ prev: false, next: false });
  useEffect(() => {
    const el = row.current;
    if (!el) return;
    const measure = () => {
      const e = rowEdges(el.scrollLeft, el.scrollWidth, el.clientWidth);
      setEdges((p) => (p.prev === e.prev && p.next === e.next ? p : e));
    };
    measure();
    el.addEventListener("scroll", measure, { passive: true });
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    ro?.observe(el);
    return () => {
      el.removeEventListener("scroll", measure);
      ro?.disconnect();
    };
  }, [games]);
  const page = (towardsEnd: boolean) => {
    const el = row.current;
    if (!el) return;
    const rtl = getComputedStyle(el).direction === "rtl";
    const left = Math.max(el.clientWidth * 0.85, 120) * (towardsEnd ? 1 : -1) * (rtl ? -1 : 1);
    const still = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    el.scrollBy({ left, behavior: still ? "auto" : "smooth" });
  };
  const arrow = "chip h-9 w-9 justify-center disabled:cursor-default disabled:opacity-40";
  return (
    <>
      {(edges.prev || edges.next) && (
        <div className="mb-2 hidden justify-end gap-1.5 [@media(hover:hover)_and_(pointer:fine)]:flex">
          <button type="button" className={arrow} disabled={!edges.prev} onClick={() => page(false)} aria-label={tr("home_recent_games_prev")} title={tr("home_recent_games_prev")}>
            <ChevronLeft size={16} className="rtl:rotate-180" aria-hidden />
          </button>
          <button type="button" className={arrow} disabled={!edges.next} onClick={() => page(true)} aria-label={tr("home_recent_games_next")} title={tr("home_recent_games_next")}>
            <ChevronRight size={16} className="rtl:rotate-180" aria-hidden />
          </button>
        </div>
      )}
      <ul ref={row} className="-mx-2 -mb-2 flex snap-x scroll-px-2 gap-3 overflow-x-auto px-2 pb-3 [scrollbar-width:thin]" data-testid="recent-games">
        {games.map((g) => (
          <li key={g.titleId} className="w-[7.75rem] shrink-0 snap-start sm:w-[8.5rem]">
            <Link to={gamePageLink(g.titleId)} className="flex min-w-0 flex-col gap-1 rounded-[var(--radius-field)]">
              <GameIcon addr={addr} game={g} />
              <span className="w-full truncate text-xs font-medium" dir="auto" title={g.name}>
                {g.name}
              </span>
              <span className="truncate font-mono text-[0.6875rem] text-[var(--color-muted)]" dir="ltr">
                {g.titleId}
              </span>
            </Link>
          </li>
        ))}
      </ul>
    </>
  );
}

/** The latest notifications, the way the bell lists them. */
export function NotificationsCard() {
  const tr = useTr();
  const all = useNotifications((s) => s.entries);
  return (
    <Card
      icon={Bell}
      title={tr("v5_home_notifications")}
      actions={
        <Link to="/notifications" className={linkClass}>
          {tr("v5_home_view_all")}
        </Link>
      }
    >
      {all.length === 0 ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("v5_home_no_notifications")}</p>
      ) : (
        <ul className="space-y-2" data-testid="home-notifications">
          {all.slice(0, 5).map((n) => {
            const { title, body, error } = notificationText(tr, n);
            return (
              <li key={n.id} className="rounded-2xl bg-[var(--color-surface)] px-4 py-2.5 text-xs">
                <div className="font-semibold [overflow-wrap:anywhere]" dir="auto">
                  {title}
                </div>
                {(error ?? body) && <div className="mt-0.5 line-clamp-2 text-[var(--color-muted)] [overflow-wrap:anywhere]">{error ?? body}</div>}
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}

/** The saved servers: one press to browse a NAS, or to add the first one. */
export function ServersCard() {
  const tr = useTr();
  const navigate = useNavigate();
  const [sources, setSources] = useState<Source[] | null>(null);
  useEffect(() => {
    let live = true;
    listSources({ quiet: true }).then(
      (s) => live && setSources(s),
      // An engine that cannot say: the card stays away rather than offering to add what may be there.
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  if (!sources) return null;
  const add = (label: string, variant: "primary" | "ghost") => (
    <Button size="sm" variant={variant} leftIcon={<Plus size={14} aria-hidden />} onClick={() => navigate("/shared-folders?add=1")}>
      {label}
    </Button>
  );
  return (
    <Card icon={Network} title={tr("network_shares")} actions={sources.length > 0 ? add(tr("sources_add"), "ghost") : undefined}>
      {sources.length === 0 ? (
        <div className="flex flex-wrap items-center gap-3">
          <p className="min-w-0 flex-1 basis-[12rem] text-xs text-[var(--color-muted)]">{tr("v5_home_servers_empty")}</p>
          {add(tr("v5_home_servers_connect"), "primary")}
        </div>
      ) : (
        <ul className="flex flex-wrap gap-2" data-testid="home-servers">
          {sources.map((s) => (
            <li key={s.id} className="flex max-w-full min-w-48 items-center gap-2 rounded-full border border-[var(--color-border-strong)] py-1.5 ps-4 pe-1.5">
              <span className="min-w-0 flex-1 truncate text-sm font-medium" dir="auto">
                {s.name}
              </span>
              {isCloud(s.protocol) ? (
                <span className="text-xs text-[var(--color-muted)]">{cloudName(s.protocol, tr)}</span>
              ) : (
                <span className="text-xs text-[var(--color-muted)] uppercase">{s.protocol}</span>
              )}
              <Button size="sm" variant="ghost" leftIcon={<FolderOpen size={14} aria-hidden />} onClick={() => navigate(`/shared-folders?browse=${encodeURIComponent(s.id)}`)}>
                {tr("sources_browse")}
              </Button>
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
          {tr("nav_console")}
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
