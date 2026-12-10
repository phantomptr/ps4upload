/**
 * A game's page in the Collection: its cover, what the PS4 has of it, the next step (install the
 * newest of what you have, make one package of the game and its update), every copy on this
 * computer with its status and actions, its add-ons, and its extra copies.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { ArrowLeft, Copy, Info, PackageCheck, PackagePlus, PencilLine, Images, Share2 } from "lucide-react";
import { getCollectionTitle, type CollectionCopy, type CollectionTitle } from "../api/collection";
import { Button, ErrorCard, Spinner } from "../components";
import { Card, PageHeader } from "../components/Card";
import { Badge } from "../components/Badge";
import { CollectionCover, ExtrasDialog } from "../components/CollectionParts";
import { ConsoleLine } from "../components/NeedConsole";
import { PackageDetailsDialog } from "../components/PackageDetailsDialog";
import { PreflightDialog } from "../components/PreflightDialog";
import { RenameDialog } from "../components/RenameDialog";
import { logAction } from "../lib/appLog";
import { extraKey, nextToInstall, stateBadge } from "../lib/collection";
import { formatBytes } from "../lib/format";
import { gamesTabLink } from "../lib/gamesTab";
import { isBusy } from "../lib/install";
import { installOffer, kindKey, libraryBadge } from "../lib/library";
import { makePackageLink, packageLinkFor } from "../lib/packageBuild";
import { useConsolesStore } from "../state/consoles";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { SharePanel } from "./Share/SharePanel";

const linkClass = "font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline";

type Loaded =
  | { state: "loading" }
  | { state: "error"; err: unknown }
  | { state: "ready"; title: CollectionTitle; ps4: boolean; ps4Error: string | null };

export default function GameHub() {
  const tr = useTr();
  const { titleId = "" } = useParams();
  const ps4 = useSelectedConsole();
  const addr = ps4?.addr;
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);

  const load = useCallback(async () => {
    try {
      const r = await getCollectionTitle(titleId, addr);
      setLoaded({ state: "ready", ...r });
    } catch (err) {
      setLoaded({ state: "error", err });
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
      <Hub title={loaded.title} ps4={loaded.ps4} ps4Error={loaded.ps4Error} addr={addr} name={ps4?.name} reload={load} />
    </div>
  );
}

function Hub({
  title: t,
  ps4,
  ps4Error,
  addr,
  name,
  reload,
}: {
  title: CollectionTitle;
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

  const active = useMemo(
    () => new Set(items.filter((i) => i.addr === addr && (i.state === "waiting" || isBusy(i))).map((i) => i.path)),
    [items, addr],
  );
  const next = nextToInstall(t, active);
  const badge = stateBadge(t);
  const byPath = new Map(t.copies.map((c) => [c.path, c]));
  const extraCount = t.copies.filter((c) => c.extra).length;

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
            <Link to={`/captures?game=${encodeURIComponent(t.titleId)}`} className="chip min-h-8 gap-1.5 px-3 text-xs">
              <Images className="h-3.5 w-3.5" aria-hidden />
              {tr("nav_captures")}
            </Link>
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
              : tr("game_summary_not_installed", { name: name || tr("ps4_default_name") })}
          </p>
          {addr && <ConsoleLine name={name} addr={addr} />}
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
            {t.copies.map((c) => (
              <CopyRow
                key={c.path}
                copy={c}
                installedVersion={t.installed?.version ?? ""}
                canInstall={!!addr && ps4}
                queued={active.has(c.path)}
                makeLink={packageLinkFor(c, t.copies)}
                onInstall={() => setPending([c.path])}
                onDetails={() => setDetails(c.path)}
              />
            ))}
          </ul>
        )}
      </Card>

      {t.addOns.length > 0 && (
        <Card title={tr("collection_addons_title")}>
          <ul className="flex flex-col gap-1 text-sm">
            {t.addOns.map((a) => (
              <li key={a.contentId} className="flex flex-wrap items-center justify-between gap-2">
                <span className="min-w-0">
                  <span className="block truncate" dir="auto">
                    {a.title || a.contentId}
                  </span>
                  <span className="block truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                    {a.contentId}
                  </span>
                </span>
                <span className="flex gap-1">
                  {a.owned && <Badge tone="muted">{tr("collection_addon_here")}</Badge>}
                  {a.installed === true && <Badge tone="muted">{tr("library_badge_on_ps4")}</Badge>}
                  {a.installed === false && <Badge tone="accent">{tr("library_badge_not_on_ps4")}</Badge>}
                </span>
              </li>
            ))}
          </ul>
        </Card>
      )}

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

function CopyRow({
  copy: c,
  installedVersion,
  canInstall,
  queued,
  makeLink,
  onInstall,
  onDetails,
}: {
  copy: CollectionCopy;
  installedVersion: string;
  canInstall: boolean;
  queued: boolean;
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
      <div className="min-w-0 flex-1">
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
          (queued ? (
            <span className="self-center text-xs text-[var(--color-muted)]">{tr("library_in_list")}</span>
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
