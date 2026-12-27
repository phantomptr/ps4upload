import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Link, useNavigate, useSearchParams } from "react-router";
import { CheckCircle2, ChevronRight, Download, ExternalLink, FilePlus, Plus, RefreshCw, Send, UserRound } from "lucide-react";
import {
  addPayloadSource,
  checkPayloadUpdates,
  downloadPayload,
  EngineError,
  listPayloadSources,
  payloadCatalog,
  payloadReleases,
  payloadUpdates,
  removePayloadSource,
  rollbackPayload,
  type CatalogPayload,
  type PayloadRelease,
  type PayloadSource,
  type PayloadUpdate,
  type PayloadVersion,
} from "../../api/engine";
import { Badge, Button, Callout, ErrorCard, OverflowMenu, Spinner, useConfirm, type OverflowMenuItem } from "../../components";
import { logAction } from "../../lib/appLog";
import { isDesktopApp, pickPayload } from "../../lib/desktop";
import { openLink } from "../../lib/webLink";
import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { formatDate } from "../../lib/formatDate";
import { GOLDHEN_PORT } from "../../lib/payloads";
import { track } from "../../state/activity";
import type { SavedConsole } from "../../state/consoles";
import { useTr, type Translator } from "../../state/lang";
import { pushNotice } from "../../state/toasts";
import { groupItems, keptCopies, libraryItems, matching, newerVersion, type LibraryItem } from "./library";
import type { PayloadSend, SendResult } from "./usePayloadSend";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** The offline sign-in: sent from Users, which checks it and backs up what it changes first. */
const SIGN_IN = "np-fake-signin";

/** What a payload is for, in the user's language (a newer engine's payload: its own English). */
function roleText(tr: Translator, item: LibraryItem): string {
  return item.custom ? "" : tr(`payload_cat_${item.id.replace(/-/g, "_")}`, item.role);
}

/**
 * Payloads › Library: every payload once, grouped by what it is for (library.ts), one line each:
 * Download it (its project's newest release, or any other one, pre-releases included), Send it,
 * Update it or go back to a version kept. The projects the user added have their own section at
 * the end. Nothing is downloaded or sent unless asked.
 */
export default function CatalogPanel({
  ps4,
  sender,
  openSources,
}: {
  ps4: SavedConsole | null;
  sender: PayloadSend;
  openSources: boolean;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const { confirm, dialog } = useConfirm();
  const [params] = useSearchParams();
  // `?q=` pre-fills the filter, so a link elsewhere can open the library on one payload.
  const [query, setQuery] = useState(() => params.get("q") ?? "");
  const [catalog, setCatalog] = useState<CatalogPayload[] | null>(null);
  const [sources, setSources] = useState<PayloadSource[]>([]);
  const [updates, setUpdates] = useState<PayloadUpdate[]>([]);
  const [checkedAt, setCheckedAt] = useState<number | null>(null);
  const [checking, setChecking] = useState(false);
  const [busyIds, setBusyIds] = useState<ReadonlySet<string>>(new Set());
  const [results, setResults] = useState<Record<string, SendResult>>({});
  const [error, setError] = useState<unknown>(null);
  const [retrying, setRetrying] = useState(false);

  const load = useCallback(async () => {
    setRetrying(true);
    try {
      const [c, s] = await Promise.all([payloadCatalog(), listPayloadSources()]);
      setCatalog(c);
      setSources(s);
      setError(null);
    } catch (e) {
      setError(e);
    } finally {
      setRetrying(false);
    }
  }, []);

  /** Newer releases of what is on this computer. `force`: ask every project again (the engine
   *  keeps each one's answer an hour, so opening the page asks little). */
  const check = useCallback(
    async (force: boolean) => {
      setChecking(true);
      try {
        const r = await checkPayloadUpdates(!force);
        setUpdates(r.updates);
        setCheckedAt(r.checkedAt);
      } catch (e) {
        if (force) pushNotice("warn", errorText(tr, e));
      } finally {
        setChecking(false);
      }
    },
    [tr],
  );

  useEffect(() => {
    void load();
    payloadUpdates()
      .then((r) => {
        setUpdates(r.updates);
        setCheckedAt(r.checkedAt);
      })
      .catch(() => undefined);
    void check(false);
    // Once per visit.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const items = libraryItems(catalog ?? [], sources);
  const shown = matching(items, query, (i) => roleText(tr, i));
  const updateOf = (id: string) => updates.find((u) => u.id === id);
  const updatable = items.filter((i) => newerVersion(i, updateOf(i.id)));

  const say = (id: string, result: SendResult | null) =>
    setResults((prev) => {
      const next = { ...prev };
      if (result) next[id] = result;
      else delete next[id];
      return next;
    });

  /** Runs one action of row `id`; how it went is said on the row. */
  const act = async (id: string, work: () => Promise<string | void>) => {
    say(id, null);
    setBusyIds((prev) => new Set(prev).add(id));
    try {
      const text = await work();
      await load();
      if (text) say(id, { ok: true, text });
    } catch (e) {
      say(id, { ok: false, text: errorText(tr, e), browserOnly: e instanceof EngineError && e.reason === "browser_only" });
    } finally {
      setBusyIds((prev) => {
        const next = new Set(prev);
        next.delete(id);
        return next;
      });
    }
  };

  const download = (i: LibraryItem, tag?: string, file?: string) =>
    act(i.id, async () => {
      const s = await track("payload_download", i.name, { detail: tag ?? i.homepage }, () => downloadPayload(i.id, tag, file));
      logAction(`payloads: ${i.id} ${s.current?.tag ?? ""} downloaded`);
      void check(false);
      const vars = { name: i.name, version: s.current?.tag ?? "" };
      return i.current ? tr("payloads_updated", vars) : tr("payloads_downloaded", vars);
    });

  const updateAll = async () => {
    for (const i of updatable) await download(i);
  };

  const switchTo = (i: LibraryItem, v: PayloadVersion) =>
    act(i.id, async () => {
      await rollbackPayload(i.id, v.tag);
      logAction(`payloads: ${i.id} set to ${v.tag}`);
      return tr("payloads_updated", { name: i.name, version: v.tag });
    });

  const remove = async (i: LibraryItem) => {
    const yes = await confirm({
      title: tr("payload_lib_remove_title", { name: i.name }),
      body: tr("payload_lib_remove_body"),
      danger: true,
      confirmLabel: tr("payload_lib_remove_yes"),
    });
    if (yes) await act(i.id, () => removePayloadSource(i.id));
  };

  const send = async (i: LibraryItem) => {
    const v = i.current;
    if (!v) return;
    if (!ps4) {
      say(i.id, { ok: false, text: tr("need_console") });
      return;
    }
    // A file of a project the user added: say exactly which one goes.
    if (i.custom) {
      const ok = await confirm({
        title: tr("payloads_send_title", { file: v.file, host: ps4.name || ps4.addr }),
        body: tr("payloads_send_body"),
        details: [
          `${tr("payloads_release")}: ${v.tag}`,
          `${tr("payloads_size")}: ${formatBytes(v.size)}`,
          ...(v.sha256 ? [`SHA-256: ${v.sha256}`] : []),
        ],
        confirmLabel: tr("payloads_send"),
      });
      if (!ok) return;
    }
    say(i.id, null);
    const result = await sender.send(v.path);
    if (result) say(i.id, result);
  };

  /** A file downloaded in a web browser, picked and sent. */
  const sendFile = async (i: LibraryItem) => {
    if (!ps4) {
      say(i.id, { ok: false, text: tr("need_console") });
      return;
    }
    const path = await pickPayload(tr("payloads_pick_title"), tr("payloads_filter_name"));
    if (!path) return;
    const result = await sender.send(path);
    if (result) say(i.id, result);
  };

  const row = (i: LibraryItem) => (
    <PayloadRow
      key={i.id}
      item={i}
      update={updateOf(i.id)}
      busy={busyIds.has(i.id)}
      sending={!!i.current && sender.sending === i.current.path}
      canSend={!sender.sending}
      result={results[i.id]}
      onDownload={(tag, file) => void download(i, tag, file)}
      onSend={i.id === SIGN_IN ? null : () => void send(i)}
      onSendFile={isDesktopApp() ? () => void sendFile(i) : null}
      onSignIn={() => void navigate("/accounts")}
      onSwitch={(v) => void switchTo(i, v)}
      onRemove={() => void remove(i)}
    />
  );

  if (!catalog) {
    if (error !== null) return <ErrorCard error={error} onRetry={() => void load()} retrying={retrying} />;
    return (
      <div aria-busy="true">
        <Spinner />
        <span className="sr-only">{tr("loading")}</span>
      </div>
    );
  }

  const groups = groupItems(shown.filter((i) => !i.custom));
  return (
    <div className="flex flex-col gap-3">
      {dialog}
      <div className="flex flex-wrap items-center gap-2">
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={tr("payloads_search_placeholder")}
          aria-label={tr("payloads_search")}
          className={`${fieldClass} sm:max-w-64`}
        />
        <Button size="sm" loading={checking} leftIcon={<RefreshCw size={12} aria-hidden />} onClick={() => void check(true)}>
          {tr("payload_lib_check")}
        </Button>
        {updatable.length > 1 && (
          <Button
            variant="primary"
            size="sm"
            leftIcon={<Download size={12} aria-hidden />}
            onClick={() => void updateAll()}
            disabled={busyIds.size > 0}
          >
            {tr("payloads_update_all", { count: updatable.length })}
          </Button>
        )}
        {checkedAt !== null && (
          <span className="text-xs text-[var(--color-muted)]">{tr("payload_lib_checked", { when: formatDate(checkedAt * 1000) })}</span>
        )}
      </div>
      {error !== null && <ErrorCard error={error} onRetry={() => void load()} retrying={retrying} />}
      {ps4 && (
        <p className="text-xs text-[var(--color-muted)]">
          {tr("payloads_send_port", { port: sender.port })}{" "}
          <Link to="/payloads?tab=send" className="underline">
            {tr("payloads_port")}
          </Link>
          {" · "}
          {tr("np_untested")}
        </p>
      )}
      {ps4 && sender.port === GOLDHEN_PORT && <Callout tone="warn" title={tr("payloads_port_9090")}>
          {tr("payloads_warn_9090")}
        </Callout>}
      {query.trim() && shown.length === 0 && (
        <p className="rounded-[var(--radius-card)] border border-dashed border-[var(--color-border)] p-6 text-center text-xs text-[var(--color-muted)]">
          {tr("payloads_search_no_match", { query: query.trim() })}
        </p>
      )}
      {groups.map((g) => (
        <section key={g.id} data-testid={`catalog-group-${g.id}`}>
          <h2 className="mb-1.5 mt-3 text-sm font-semibold">{tr(`payloads_group_${g.id}`)}</h2>
          <ul className="surface-panel divide-y divide-[var(--color-border)] overflow-hidden">{g.items.map(row)}</ul>
        </section>
      ))}
      <SourcesSection scrollTo={openSources} onAdded={load}>
        {shown.filter((i) => i.custom).map(row)}
      </SourcesSection>
    </div>
  );
}

/** One payload: its name, what it is for and which version is here, with the one thing to do
 *  next. Its versions open under it; the rest is behind ⋯. */
function PayloadRow({
  item,
  update,
  busy,
  sending,
  canSend,
  result,
  onDownload,
  onSend,
  onSendFile,
  onSignIn,
  onSwitch,
  onRemove,
}: {
  item: LibraryItem;
  /** What the last check for updates said about it. */
  update: PayloadUpdate | undefined;
  busy: boolean;
  sending: boolean;
  canSend: boolean;
  /** How the last action on it went. */
  result: SendResult | undefined;
  onDownload: (tag?: string, file?: string) => void;
  /** Null for the sign-in, which Users sends. */
  onSend: (() => void) | null;
  /** Picks a file and sends it; null where a file can't be picked. */
  onSendFile: (() => void) | null;
  onSignIn: () => void;
  onSwitch: (v: PayloadVersion) => void;
  onRemove: () => void;
}) {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  const { current } = item;
  const detailsId = `payload-details-${item.id}`;
  const newer = newerVersion(item, update);
  const kept = keptCopies(item);
  const page = () => void openLink(item.homepage);
  const menu: OverflowMenuItem[] = [
    ...(item.downloadable ? [{ label: tr("payloads_other_versions"), onSelect: () => setOpen(true) }] : []),
    ...kept.newer.map((v) => ({
      label: tr("payloads_update_to", { version: v.tag }),
      onSelect: () => onSwitch(v),
      disabled: busy,
    })),
    ...kept.older.map((v) => ({
      label: tr("payloads_rollback", { version: v.tag }),
      onSelect: () => onSwitch(v),
      disabled: busy,
    })),
    ...(item.homepage ? [{ label: tr("payload_lib_project"), onSelect: page, separator: true }] : []),
    ...(item.custom || current
      ? [
          {
            label: tr(item.custom ? "payload_lib_remove_yes" : "payloads_delete_download"),
            onSelect: onRemove,
            disabled: busy,
            destructive: true,
            separator: true,
          },
        ]
      : []),
  ];
  return (
    <li data-testid={`payload-row-${item.id}`}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-4 py-2.5">
        {/* Floor the text's width to min(100%,14rem), so at a large text size the buttons wrap onto
            a new line instead of squeezing the name to one letter a line. */}
        <button
          type="button"
          className="flex min-h-9 min-w-[min(100%,14rem)] flex-1 items-center gap-2.5 text-start"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          aria-controls={detailsId}
        >
          <ChevronRight
            size={14}
            aria-hidden
            className={`shrink-0 text-[var(--color-muted)] transition-transform ${open ? "rotate-90" : "rtl:rotate-180"}`}
          />
          <span className="min-w-0">
            <span className="flex flex-wrap items-center gap-x-2">
              <span className="text-sm font-medium" dir="auto">
                {item.name}
              </span>
              {current && <span className="text-xs text-[var(--color-muted)]">{current.tag}</span>}
            </span>
            <span className="block break-words text-xs text-[var(--color-muted)]">
              {item.custom ? <span dir="ltr">{item.homepage}</span> : roleText(tr, item)}
            </span>
            {update?.error && <span className="block text-xs text-[var(--color-warn)]">{tr("payload_lib_check_failed")}</span>}
          </span>
        </button>
        <div className="flex flex-wrap items-center gap-2">
          {!current && item.downloadable && (
            <Button
              size="sm"
              leftIcon={<Download size={12} aria-hidden />}
              onClick={() => onDownload()}
              loading={busy}
              aria-label={tr("payload_lib_download_name", { name: item.name })}
            >
              {tr("payload_lib_download")}
            </Button>
          )}
          {!item.downloadable && (
            <Button size="sm" leftIcon={<ExternalLink size={12} aria-hidden />} onClick={page}>
              {tr("payload_lib_project")}
            </Button>
          )}
          {newer && (
            <Button
              variant="primary"
              size="sm"
              leftIcon={<RefreshCw size={12} aria-hidden />}
              onClick={() => onDownload()}
              loading={busy}
            >
              {tr("payloads_update_to", { version: newer })}
            </Button>
          )}
          {current && onSend && (
            <Button
              variant={newer ? "secondary" : "primary"}
              size="sm"
              leftIcon={<Send size={12} aria-hidden />}
              onClick={onSend}
              loading={sending}
              disabled={busy || !canSend}
              aria-label={tr("payload_lib_send_name", { name: item.name })}
            >
              {tr(sending ? "payloads_sending" : "payloads_send")}
            </Button>
          )}
          {current && !onSend && (
            <Button size="sm" leftIcon={<UserRound size={12} aria-hidden />} onClick={onSignIn}>
              {tr("nav_users")}
            </Button>
          )}
          {menu.length > 0 && <OverflowMenu items={menu} ariaLabel={tr("payloads_row_more", { name: item.name })} />}
        </div>
      </div>
      {open && (
        <div id={detailsId} className="flex flex-col gap-3 px-4 pb-3 ps-[2.625rem] text-xs">
          {current && (
            <div className="text-[var(--color-muted)]">
              <p>{tr("payload_lib_current", { version: current.tag, size: formatBytes(current.size) })}</p>
              <p className="break-all font-mono" dir="ltr">
                {current.file}
                {current.sha256 && ` · SHA-256 ${current.sha256}`}
              </p>
            </div>
          )}
          {item.downloadable ? (
            <PayloadVersions id={item.id} current={current} busy={busy} onDownload={onDownload} />
          ) : (
            <p>{tr("payload_lib_page_only")}</p>
          )}
        </div>
      )}
      {result && (
        <p
          role="status"
          className={`error-text mx-4 mb-3 text-xs break-words ${result.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}
        >
          {result.text}
        </p>
      )}
      {result?.browserOnly && (
        <div className="mx-4 mb-3 flex flex-wrap gap-2">
          <Button
            size="sm"
            leftIcon={<ExternalLink size={12} aria-hidden />}
            onClick={() => void openLink(item.releasesUrl)}
          >
            {tr("payloads_open_release")}
          </Button>
          {/* The sign-in's file is chosen on Users. */}
          {!onSend && (
            <Button size="sm" leftIcon={<UserRound size={12} aria-hidden />} onClick={onSignIn}>
              {tr("nav_users")}
            </Button>
          )}
          {onSend && onSendFile && (
            <Button size="sm" leftIcon={<FilePlus size={12} aria-hidden />} onClick={onSendFile} disabled={!canSend}>
              {tr("payloads_choose")}
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

/** How many versions show before "Show all". */
const VERSIONS_SHOWN = 5;

/** A payload's releases, pre-releases included, each with its download. Read when opened. */
function PayloadVersions({
  id,
  current,
  busy,
  onDownload,
}: {
  id: string;
  current: PayloadVersion | null;
  busy: boolean;
  onDownload: (tag: string, file?: string) => void;
}) {
  const tr = useTr();
  const [list, setList] = useState<PayloadRelease[] | null>(null);
  const [failed, setFailed] = useState<unknown>(null);
  const [all, setAll] = useState(false);
  useEffect(() => {
    let live = true;
    payloadReleases(id).then(
      (l) => live && setList(l),
      (e: unknown) => live && setFailed(e),
    );
    return () => {
      live = false;
    };
  }, [id]);

  if (failed !== null) return <p className="error-text text-[var(--color-muted)]">{errorText(tr, failed)}</p>;
  if (!list) {
    return (
      <p className="flex items-center gap-2 text-[var(--color-muted)]">
        <Spinner size={12} /> {tr("payloads_versions_loading")}
      </p>
    );
  }
  if (list.length === 0) return <p className="text-[var(--color-muted)]">{tr("payloads_versions_none")}</p>;
  return (
    <div data-testid={`payload-versions-${id}`}>
      <h3 className="mb-1 font-semibold">{tr("payloads_versions")}</h3>
      <ul className="divide-y divide-[var(--color-border)]">
        {(all ? list : list.slice(0, VERSIONS_SHOWN)).map((v) => {
          const here = v.tag === current?.tag;
          return (
            <li key={v.tag} className="flex flex-wrap items-center justify-between gap-2 py-1.5">
              <span className="flex min-w-0 flex-wrap items-center gap-2">
                <span className="break-all font-medium">{v.tag}</span>
                {v.prerelease && <Badge tone="warn">{tr("payloads_prerelease")}</Badge>}
                <span className="text-[var(--color-muted)]">{v.publishedAt.slice(0, 10)}</span>
              </span>
              <span className="flex flex-wrap items-center gap-2">
                {here && (
                  <span className="inline-flex items-center gap-1 text-[var(--color-good)]">
                    <CheckCircle2 size={11} aria-hidden />
                    {tr("payloads_on_this_computer")}
                    {/* A release with several builds: say which one is here. */}
                    {v.files.length > 1 && (
                      <span className="break-all font-mono" dir="ltr">
                        {current.file}
                      </span>
                    )}
                  </span>
                )}
                {v.files
                  .filter((f) => !here || f.name !== current.file)
                  .map((f) => (
                    <Button
                      key={f.name}
                      variant="ghost"
                      size="sm"
                      leftIcon={<Download size={11} aria-hidden />}
                      disabled={busy}
                      onClick={() => onDownload(v.tag, f.name)}
                      title={`${f.name} · ${formatBytes(f.size)}`}
                    >
                      {v.files.length > 1 ? f.name : tr("payload_lib_download")}
                    </Button>
                  ))}
              </span>
            </li>
          );
        })}
      </ul>
      {list.length > VERSIONS_SHOWN && !all && (
        <button type="button" className="mt-1 underline" onClick={() => setAll(true)}>
          {tr("payloads_versions_all", { count: list.length })}
        </button>
      )}
    </div>
  );
}

/** The projects the user added, and adding one by its link. */
function SourcesSection({
  scrollTo,
  onAdded,
  children,
}: {
  scrollTo: boolean;
  onAdded: () => Promise<void>;
  children: ReactNode[];
}) {
  const tr = useTr();
  const [url, setUrl] = useState("");
  const [hint, setHint] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    if (scrollTo) ref.current?.scrollIntoView({ block: "start" });
  }, [scrollTo]);

  const add = async (e: FormEvent) => {
    e.preventDefault();
    const u = url.trim();
    if (!u || busy) return;
    setBusy(true);
    setError(null);
    try {
      await addPayloadSource({ url: u, assetHint: hint.trim() });
      logAction("payloads: source added from a link");
      setUrl("");
      setHint("");
      await onAdded();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section ref={ref} data-testid="payload-sources" aria-labelledby="payload-sources-heading" className="mt-3">
      <h2 id="payload-sources-heading" className="mb-1.5 text-sm font-semibold">
        {tr("payload_lib_sources")}
      </h2>
      <p className="mb-2 text-xs text-[var(--color-muted)]">{tr("payload_lib_sources_intro")}</p>
      {children.length > 0 && (
        <ul className="surface-panel mb-3 divide-y divide-[var(--color-border)] overflow-hidden">{children}</ul>
      )}
      {error !== null && (
        <div className="mb-3">
          <ErrorCard error={error} />
        </div>
      )}
      <form onSubmit={(e) => void add(e)} className="surface-panel flex flex-col gap-2 p-4 sm:flex-row sm:items-end">
        <label className="flex flex-[2] flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("payload_lib_add_url")}</span>
          <input
            className={fieldClass}
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://github.com/owner/repo"
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
          />
        </label>
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("payload_lib_asset_hint")}</span>
          <input className={fieldClass} value={hint} onChange={(e) => setHint(e.target.value)} autoComplete="off" dir="ltr" />
        </label>
        <Button type="submit" loading={busy} disabled={!url.trim()} leftIcon={<Plus className="h-4 w-4" aria-hidden />}>
          {tr("payload_lib_add")}
        </Button>
      </form>
    </section>
  );
}
