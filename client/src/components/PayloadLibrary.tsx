import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { Download, ExternalLink, Library, Loader2, Plus, RefreshCw, RotateCcw, Send, Trash2 } from "lucide-react";
import {
  addPayloadSource,
  checkPayloadUpdates,
  downloadPayload,
  listPayloadSources,
  payloadCatalog,
  payloadUpdates,
  removePayloadSource,
  rollbackPayload,
  type CatalogPayload,
  type PayloadSource,
  type PayloadUpdate,
} from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";
import { EmptyState } from "./EmptyState";
import { ErrorCard } from "./ErrorCard";
import { logAction } from "../lib/appLog";
import { openExternal } from "../lib/desktop";
import { formatBytes } from "../lib/format";
import { track } from "../state/activity";
import { useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

function Ext({ url, children }: { url: string; children: ReactNode }) {
  return (
    <a
      href={url}
      target="_blank"
      rel="noreferrer"
      onClick={(e) => {
        e.preventDefault();
        void openExternal(url);
      }}
      className="inline-flex items-center gap-1 text-xs font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
    >
      {children}
      <ExternalLink className="h-3 w-3" aria-hidden />
    </a>
  );
}

/** Known PS4 payloads (links: `show="library"`), or the sources the user added (GitHub/Gitea
 *  releases), their updates and kept versions (`show="sources"`). A downloaded version goes out
 *  through the screen's own send. */
export function PayloadLibrary({
  show,
  onSend,
  canSend,
}: {
  show: "library" | "sources";
  onSend: (path: string) => void;
  canSend: boolean;
}) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [catalog, setCatalog] = useState<CatalogPayload[]>([]);
  const [sources, setSources] = useState<PayloadSource[] | null>(null);
  const [updates, setUpdates] = useState<PayloadUpdate[]>([]);
  const [checkedAt, setCheckedAt] = useState<number | null>(null);
  const [busy, setBusy] = useState<string>("");
  const [error, setError] = useState<unknown>(null);
  const [url, setUrl] = useState("");
  const [hint, setHint] = useState("");

  const load = useCallback(async () => {
    try {
      const [c, s, u] = await Promise.all([payloadCatalog(), listPayloadSources(), payloadUpdates()]);
      setCatalog(c);
      setSources(s);
      setUpdates(u.updates);
      setCheckedAt(u.checkedAt);
    } catch (e) {
      setError(e);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const run = async (key: string, job: () => Promise<unknown>, reload = true) => {
    setBusy(key);
    setError(null);
    try {
      await job();
      if (reload) await load();
    } catch (e) {
      setError(e);
    } finally {
      setBusy("");
    }
  };

  const addCatalog = (c: CatalogPayload) =>
    run(`add:${c.id}`, async () => {
      await addPayloadSource({ catalogId: c.id });
      logAction(`payloads: source ${c.id} added`);
    });

  const addUrl = (e: FormEvent) => {
    e.preventDefault();
    const u = url.trim();
    if (!u) return;
    void run("add:url", async () => {
      await addPayloadSource({ url: u, assetHint: hint.trim() });
      logAction(`payloads: source added from a link`);
      setUrl("");
      setHint("");
    });
  };

  const download = (s: PayloadSource) =>
    run(`dl:${s.id}`, () =>
      track("payload_download", s.name, { detail: s.releasesUrl }, () => downloadPayload(s.id)),
    );

  const check = () =>
    run("check", async () => {
      const r = await checkPayloadUpdates();
      setUpdates(r.updates);
      setCheckedAt(r.checkedAt);
    }, false);

  const remove = async (s: PayloadSource) => {
    const yes = await confirm({
      title: tr("payload_lib_remove_title", { name: s.name }),
      body: tr("payload_lib_remove_body"),
      danger: true,
      confirmLabel: tr("payload_lib_remove_yes"),
    });
    if (yes) void run(`rm:${s.id}`, () => removePayloadSource(s.id));
  };

  const added = new Set((sources ?? []).map((s) => s.id));
  const updateOf = (id: string) => updates.find((u) => u.id === id);

  const failed = error !== null && (
    <ErrorCard error={error} onRetry={() => void run("retry", () => Promise.resolve())} retrying={busy === "retry"} />
  );
  return (
    <>
      {dialog}
      {show === "sources" && (
      <Card
        title={tr("payload_lib_sources")}
        actions={
          <Button onClick={() => void check()} disabled={busy !== "" || !sources?.some((s) => s.current)}>
            {busy === "check" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <RefreshCw className="h-4 w-4" aria-hidden />}
            {tr("payload_lib_check")}
          </Button>
        }
      >
        <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("payload_lib_sources_intro")}</p>
        {failed && <div className="mb-3">{failed}</div>}
        {checkedAt !== null && (
          <p className="mb-2 text-xs text-[var(--color-muted)]">
            {tr("payload_lib_checked", { when: formatDate(checkedAt * 1000) })}
          </p>
        )}
        {sources === null ? (
          <Loader2 className="h-4 w-4 animate-spin" aria-label={tr("loading")} />
        ) : sources.length === 0 ? (
          <EmptyState icon={Library} title={tr("payload_lib_no_sources")} />
        ) : (
          <ul className="flex flex-col divide-y divide-[var(--color-border)]">
            {sources.map((s) => {
              const u = updateOf(s.id);
              const older = s.current ? s.versions.slice(s.versions.findIndex((v) => v.tag === s.current?.tag) + 1) : [];
              return (
                <li key={s.id} className="flex flex-col gap-2 py-3">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <p className="text-sm font-medium" dir="auto">
                        {s.name}
                      </p>
                      <p className="text-xs text-[var(--color-muted)]" dir="auto">
                        {s.current
                          ? tr("payload_lib_current", { version: s.current.tag, size: formatBytes(s.current.size) })
                          : tr("payload_lib_not_downloaded")}
                        {u?.newer && u.latest && (
                          <span className="ms-2 font-medium text-[var(--color-accent-bright)]">
                            {tr("payload_lib_update", { version: u.latest })}
                          </span>
                        )}
                        {u?.error && <span className="ms-2 text-[var(--color-warn)]">{tr("payload_lib_check_failed")}</span>}
                      </p>
                      <Ext url={s.releasesUrl}>{tr("payload_lib_releases")}</Ext>
                    </div>
                    <div className="flex flex-wrap items-center gap-1">
                      {s.current && (
                        <Button
                          variant="primary"
                          onClick={() => s.current && onSend(s.current.path)}
                          disabled={!canSend}
                          aria-label={tr("payload_lib_send_name", { name: s.name })}
                        >
                          <Send className="h-4 w-4" aria-hidden />
                          {tr("payloads_send")}
                        </Button>
                      )}
                      <Button
                        onClick={() => void download(s)}
                        disabled={busy !== ""}
                        aria-label={tr("payload_lib_download_name", { name: s.name })}
                      >
                        {busy === `dl:${s.id}` ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Download className="h-4 w-4" aria-hidden />}
                        {tr(s.current ? "payload_lib_download_newest" : "payload_lib_download")}
                      </Button>
                      {older.length > 0 && (
                        <Button
                          variant="ghost"
                          onClick={() => void run(`rb:${s.id}`, () => rollbackPayload(s.id))}
                          disabled={busy !== ""}
                          title={tr("payload_lib_rollback_to", { version: older[0].tag })}
                        >
                          <RotateCcw className="h-4 w-4" aria-hidden />
                          {tr("payload_lib_rollback_to", { version: older[0].tag })}
                        </Button>
                      )}
                      <Button
                        variant="danger"
                        onClick={() => void remove(s)}
                        disabled={busy !== ""}
                        aria-label={tr("payload_lib_remove_name", { name: s.name })}
                      >
                        <Trash2 className="h-4 w-4" aria-hidden />
                      </Button>
                    </div>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
        <form onSubmit={addUrl} className="mt-3 flex flex-col gap-2 sm:flex-row sm:items-end">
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
          <Button type="submit" disabled={busy !== "" || !url.trim()}>
            <Plus className="h-4 w-4" aria-hidden />
            {tr("payload_lib_add")}
          </Button>
        </form>
      </Card>
      )}

      {show === "library" && (
      <Card title={tr("payload_lib_catalog")}>
        <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("payload_lib_catalog_intro")}</p>
        {failed && <div className="mb-3">{failed}</div>}
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {catalog.map((c) => (
            <li key={c.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <div className="min-w-0 flex-1">
                <p className="text-sm font-medium">{c.name}</p>
                <p className="text-xs text-[var(--color-muted)]">{tr(`payload_cat_${c.id.replace(/-/g, "_")}`)}</p>
                <div className="flex gap-3">
                  <Ext url={c.homepage}>{tr("payload_lib_project")}</Ext>
                  <Ext url={c.releasesUrl}>{tr("payload_lib_releases")}</Ext>
                </div>
              </div>
              {c.assetHint ? (
                <Button
                  onClick={() => void addCatalog(c)}
                  disabled={busy !== "" || added.has(c.id)}
                  aria-label={tr("payload_lib_add_name", { name: c.name })}
                >
                  <Plus className="h-4 w-4" aria-hidden />
                  {tr(added.has(c.id) ? "payload_lib_added" : "payload_lib_add_source")}
                </Button>
              ) : (
                <span className="text-xs text-[var(--color-muted)]">{tr("payload_lib_page_only")}</span>
              )}
            </li>
          ))}
        </ul>
      </Card>
      )}
    </>
  );
}
