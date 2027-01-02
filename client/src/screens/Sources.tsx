import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { useNavigate, useSearchParams } from "react-router";
import clsx from "clsx";
import { ArrowUp, Cloud, ExternalLink, File, Folder, FolderSearch, LayoutGrid, Loader2, LogIn, LogOut, Network, PackagePlus, Pencil, Plus, RefreshCw, Send, Server, ShieldCheck, Trash2, X } from "lucide-react";
import {
  acceptSourceKey,
  addSource,
  browseSource,
  deleteSource,
  listCloudServices,
  listSourceShares,
  listSources,
  signOutOfCloud,
  sourcePath,
  testSource,
  testSourceForm,
  updateSource,
  SOURCE_PROTOCOLS,
  type CloudService,
  type ServerProtocol,
  type Source,
  type SourceEntry,
  type SourceForm,
  type SourceProtocol,
  type SourceTest,
} from "../api/engine";
import { getCollectionSettings, putCollectionSettings } from "../api/collection";
import { Button, EmptyState, ErrorCard, Spinner } from "../components";
import { Card } from "../components/Card";
import { SectionHeading } from "../components/SectionHeading";
import { Dialog } from "../components/Dialog";
import { logAction } from "../lib/appLog";
import { CLOUD_KEY_GUIDE, cloudName, isCloud } from "../lib/cloudDrives";
import { errorText, explainReason, plainText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { GAMES_LINK } from "../lib/gamesTab";
import { isPackagePath } from "../lib/install";
import { parseFolders, uniqueFolders } from "../lib/library";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { openLink } from "../lib/webLink";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { useConfirm } from "../components/ConfirmDialog";
import { namesIn } from "../lib/folderNames";
import { remoteName, sendFromSource } from "../state/sourceSend";
import { protocolName } from "../lib/places";
import { AddPlace } from "./AddPlace";
import { CloudSignIn } from "./CloudSignIn";

/** The game folders as saved on this device (Games keeps them the same as the engine's). */
const LIBRARY_FOLDERS_KEY = "ps4upload.library.folders";

const DEFAULT_PORTS: Record<ServerProtocol, number> = {
  smb: 445,
  ftp: 21,
  ftps: 21,
  sftp: 22,
  webdav: 80,
  webdavs: 443,
  nfs: 2049,
};

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

type Notice = { tone: "good" | "bad"; text: string };

export function ServersSection() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const [sources, setSources] = useState<Source[] | null>(null);
  const [loadError, setLoadError] = useState<unknown>(null);
  /** The form with every field: a saved source, or a new one with what is known of it. */
  const [editing, setEditing] = useState<Source | { form?: SourceForm } | null>(null);
  /** Adding a place by what it is. */
  const [adding, setAdding] = useState(false);
  const [browsing, setBrowsing] = useState<Source | null>(null);
  const [removing, setRemoving] = useState<Source | null>(null);
  /** The saved cloud drive that is being signed in to. */
  const [signingIn, setSigningIn] = useState<Source | null>(null);
  const [services, setServices] = useState<CloudService[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [tests, setTests] = useState<Record<string, SourceTest | "busy">>({});

  const load = useCallback(async () => {
    try {
      setSources(await listSources());
      setLoadError(null);
    } catch (e) {
      setLoadError(e);
    }
  }, []);

  useEffect(() => {
    void load();
    // An engine that has no cloud drives: none are offered.
    listCloudServices({ quiet: true }).then(setServices, () => {});
  }, [load]);

  // Every server is looked at once the list is in, so the dots mean something. Quietly: a server
  // that is off is the dot's to say, not a red line under each. Not the cloud drives: the engine knows
  // whether they are signed in, and a look uses up the few requests Baidu allows.
  const [status, setStatus] = useState<Record<string, ServerStatus>>({});
  const check = useCallback((list: readonly Source[]) => {
    for (const s of list) {
      if (isCloud(s.protocol)) continue;
      testSource(s.id, { quiet: true }).then(
        (r) => setStatus((m) => ({ ...m, [s.id]: serverStatus(r) })),
        () => setStatus((m) => ({ ...m, [s.id]: "offline" })),
      );
    }
  }, []);
  const ids = sources?.map((s) => s.id).join(" ") ?? "";
  const latest = useRef(sources);
  useEffect(() => {
    latest.current = sources;
  }, [sources]);
  useEffect(() => {
    if (ids) check(latest.current ?? []);
  }, [ids, check]);
  const refresh = async () => {
    setStatus({});
    await load();
    check(latest.current ?? []);
  };

  // /shared-folders?add=1 and ?edit=<id>: straight to the form.
  const [params, setParams] = useSearchParams();
  useEffect(() => {
    if (sources === null) return;
    const edit = params.get("edit");
    const browse = params.get("browse");
    if (browse) setBrowsing(sources.find((s) => s.id === browse) ?? null);
    else if (params.get("add")) setAdding(true);
    else if (edit) setEditing(sources.find((s) => s.id === edit) ?? null);
    else return;
    setParams({}, { replace: true });
  }, [sources, params, setParams]);

  const test = async (s: Source) => {
    setTests((t) => ({ ...t, [s.id]: "busy" }));
    try {
      const r = await testSource(s.id);
      setTests((t) => ({ ...t, [s.id]: r }));
      setStatus((m) => ({ ...m, [s.id]: serverStatus(r) }));
      // The sign-in may have ended: the list says so, and then offers to sign in again.
      if (isCloud(s.protocol) && !r.ok) await load();
    } catch (e) {
      setTests((t) => ({ ...t, [s.id]: { ok: false, error: errorText(tr, e), reason: "", hint: "", hostKey: "" } }));
    }
  };

  const trust = async (s: Source, fingerprint: string) => {
    try {
      await acceptSourceKey(s.id, fingerprint);
      logAction(`sources: trusted the key of ${s.id}`);
      await load();
      await test(s);
    } catch (e) {
      setNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  const signOut = async (s: Source) => {
    try {
      await signOutOfCloud(s.id);
      logAction(`sources: signed out of a cloud drive (${s.protocol})`);
      setTests(({ [s.id]: _gone, ...rest }) => rest);
      if (browsing?.id === s.id) setBrowsing(null);
      await load();
    } catch (e) {
      setNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  const remove = async (s: Source) => {
    setRemoving(null);
    try {
      await deleteSource(s.id);
      logAction(`sources: removed ${logName(s)}`);
      if (browsing?.id === s.id) setBrowsing(null);
      await load();
    } catch (e) {
      setNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  return (
    <section aria-labelledby="servers-heading" className="flex flex-col gap-4">
      <SectionHeading
        id="servers-heading"
        icon={Network}
        title={tr("sources_saved")}
        description={tr("sources_intro")}
        right={
          <>
            <Button variant="ghost" onClick={() => void refresh()}>
              <RefreshCw className="h-4 w-4" aria-hidden />
              {tr("refresh")}
            </Button>
            <Button variant="primary" onClick={() => setAdding(true)}>
              <Plus className="h-4 w-4" aria-hidden />
              {tr("sources_add")}
            </Button>
          </>
        }
      />

      {notice && <NoticeLine notice={notice} onClose={() => setNotice(null)} />}

      <Card>
        {loadError !== null ? (
          <ErrorCard error={loadError} onRetry={() => void load()} />
        ) : sources === null ? (
          <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Spinner />
            {tr("loading")}
          </p>
        ) : sources.length === 0 ? (
          <EmptyState icon={Server} title={tr("sources_empty_title")} body={tr("sources_empty")} />
        ) : (
          <ul className="flex flex-col gap-3">
            {sources.map((s) => (
              <SourceRow
                key={s.id}
                source={s}
                test={tests[s.id]}
                status={shownStatus(s, status[s.id])}
                onTest={() => void test(s)}
                onTrust={(fp) => void trust(s, fp)}
                onEdit={() => setEditing(s)}
                onRemove={() => setRemoving(s)}
                onBrowse={() => setBrowsing(s)}
                onSignIn={() => setSigningIn(s)}
                onSignOut={() => void signOut(s)}
              />
            ))}
          </ul>
        )}
        <p className="mt-3 text-xs text-[var(--color-muted)]">{tr("sources_password_note")}</p>
      </Card>

      {browsing && (
        <Browser
          key={browsing.id}
          source={browsing}
          addr={ps4?.addr}
          onClose={() => setBrowsing(null)}
          onNotice={setNotice}
          onCloudFailed={load}
        />
      )}

      {adding && (
        <AddPlace
          services={services}
          onClose={() => setAdding(false)}
          onCloud={(p) => {
            setAdding(false);
            setEditing({ form: { name: cloudName(p, tr), protocol: p, host: "" } });
          }}
          onEveryField={(form) => {
            setAdding(false);
            setEditing({ form });
          }}
          onAdded={(s, protocol) => {
            setAdding(false);
            setStatus((m) => ({ ...m, [s.id]: "reachable" }));
            setNotice({ tone: "good", text: tr("place_connected", { name: s.name, protocol: protocolName(protocol) }) });
            setBrowsing(s);
            void load();
          }}
        />
      )}

      {editing && (
        <SourceDialog
          source={"id" in editing ? editing : null}
          start={"id" in editing ? undefined : editing.form}
          services={services}
          onClose={() => setEditing(null)}
          onSaved={(s) => {
            setEditing(null);
            void load();
            if (!s.cloud) void test(s);
            // Only its name or start folder changed: the sign-in stands.
            else if (s.cloud.signIn !== "ok") setSigningIn(s);
          }}
        />
      )}

      {signingIn && isCloud(signingIn.protocol) && (
        <Dialog title={signingIn.name} onClose={() => setSigningIn(null)}>
          <CloudSignIn
            id={signingIn.id}
            service={cloudName(signingIn.protocol, tr)}
            onDone={() => {
              const id = signingIn.id;
              logAction(`sources: signed in to a cloud drive (${signingIn.protocol})`);
              void load().then(() => {
                setSigningIn(null);
                setBrowsing(latest.current?.find((s) => s.id === id) ?? signingIn);
              });
            }}
          />
        </Dialog>
      )}

      {removing && (
        <Dialog title={tr("sources_remove")} onClose={() => setRemoving(null)}>
          <div className="flex flex-col gap-3">
            <p className="text-sm">{tr("sources_remove_confirm", { name: removing.name })}</p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button onClick={() => setRemoving(null)}>{tr("cancel")}</Button>
              <Button variant="danger" onClick={() => void remove(removing)}>
                {tr("sources_remove")}
              </Button>
            </div>
          </div>
        </Dialog>
      )}
    </section>
  );
}

function NoticeLine({ notice, onClose }: { notice: Notice; onClose: () => void }) {
  const tr = useTr();
  return (
    <div
      role="status"
      className={clsx(
        "flex items-start justify-between gap-3 rounded-[var(--radius-field)] px-4 py-3 text-sm",
        notice.tone === "good"
          ? "bg-[var(--color-good-soft)] text-[var(--color-good)]"
          : "bg-[var(--color-bad-soft)] text-[var(--color-bad)]",
      )}
    >
      <span className="whitespace-pre-line">{notice.text}</span>
      <button type="button" onClick={onClose} aria-label={tr("dismiss")} title={tr("dismiss")}>
        <X className="h-4 w-4" aria-hidden />
      </button>
    </div>
  );
}

/** A source in the app's log: its ID holds the name it was given, which stays out for a cloud drive. */
function logName(s: Source): string {
  return s.cloud ? "a cloud drive" : s.id;
}

function protocolLabel(tr: (k: string) => string, p: SourceProtocol): string {
  return isCloud(p) ? cloudName(p, tr) : tr(`sources_proto_${p}`);
}

/** How trying a source went, with the server key to trust when that is what stands in the way. */
function TestResult({ result, onTrust }: { result: SourceTest; onTrust?: (fingerprint: string) => void }) {
  const tr = useTr();
  if (result.ok) return <p className="text-sm text-[var(--color-good)]">{tr("sources_test_ok")}</p>;
  if (result.hostKey) {
    const changed = /changed/i.test(result.error);
    return (
      <div className="flex flex-col gap-2 text-sm">
        <p className="text-[var(--color-warn)]">
          {tr(changed ? "sources_host_key_changed" : "sources_host_key_new", { fingerprint: result.hostKey })}
        </p>
        {onTrust ? (
          <div>
            <Button onClick={() => onTrust(result.hostKey)}>
              <ShieldCheck className="h-4 w-4" aria-hidden />
              {tr("sources_trust")}
            </Button>
          </div>
        ) : (
          <p className="text-[var(--color-muted)]">{tr("sources_trust_after_save")}</p>
        )}
      </div>
    );
  }
  return (
    <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
      {result.reason ? plainText(tr, explainReason(result.reason, result.error)) : tr("sources_test_failed", { error: result.error })}
      {result.hint ? `\n${result.hint}` : ""}
    </p>
  );
}

type ServerStatus = "reachable" | "auth-failed" | "signed-out" | "offline";

/** What trying a server says of it: it answers; it answers but will not let this app in (the sign-in, or
 *  a key not trusted yet); or it does not answer. */
export function serverStatus(r: SourceTest): ServerStatus {
  if (r.ok) return "reachable";
  // By the engine's reason alone: the text can name the server or a folder (design-nas).
  if (r.hostKey || r.reason === "source_auth" || r.reason === "source_host_key") return "auth-failed";
  if (r.reason === "cloud_signed_out" || r.reason === "cloud_not_signed_in") return "signed-out";
  const away = r.reason === "source_unreachable" || r.reason === "cloud_unreachable" || r.reason === "";
  return away ? "offline" : "reachable";
}

/** What the engine last said about a source: a cloud drive's sign-in needs no look to know. */
export function shownStatus(s: Pick<Source, "cloud">, looked: ServerStatus | undefined): ServerStatus | undefined {
  if (!s.cloud) return looked;
  return s.cloud.signIn === "ok" ? (looked ?? "reachable") : "signed-out";
}

function StatusLine({ status }: { status: ServerStatus | undefined }) {
  const tr = useTr();
  const [color, key] =
    status === "reachable"
      ? ["bg-[var(--color-good)]", "conn_status_ok"]
      : status === "auth-failed"
        ? ["bg-[var(--color-bad)]", "conn_status_auth"]
        : status === "signed-out"
          ? ["bg-[var(--color-warn)]", "conn_status_signed_out"]
          : status === "offline"
            ? ["bg-[var(--color-muted)]", "conn_status_offline"]
            : ["bg-[var(--color-border)]", "conn_status_unknown"];
  return (
    <span className="inline-flex min-h-9 items-center gap-1.5 text-xs text-[var(--color-muted)]">
      <span className={clsx("h-2 w-2 rounded-full", color)} aria-hidden />
      {tr(key)}
    </span>
  );
}

function SourceRow({
  source,
  test,
  status,
  onTest,
  onTrust,
  onEdit,
  onRemove,
  onBrowse,
  onSignIn,
  onSignOut,
}: {
  source: Source;
  test?: SourceTest | "busy";
  status?: ServerStatus;
  onTest: () => void;
  onTrust: (fingerprint: string) => void;
  onEdit: () => void;
  onRemove: () => void;
  onBrowse: () => void;
  onSignIn: () => void;
  onSignOut: () => void;
}) {
  const tr = useTr();
  const signedOut = source.cloud !== undefined && source.cloud.signIn !== "ok";
  const where = [source.host, source.share, source.startPath].filter(Boolean).join(" · ");
  return (
    <li className="surface-panel flex flex-col gap-2 p-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-[1_1_12rem]">
          <p className="flex items-center gap-1.5 text-sm font-medium">
            {source.cloud && <Cloud className="h-4 w-4 shrink-0 text-[var(--color-accent)]" aria-hidden />}
            <span className="truncate" dir="auto">
              {source.name}
            </span>
          </p>
          {source.cloud ? (
            <p className="truncate text-xs text-[var(--color-muted)]">
              {protocolLabel(tr, source.protocol)}
              {source.cloud.account && (
                <>
                  {" · "}
                  <bdi>{source.cloud.account}</bdi>
                </>
              )}
            </p>
          ) : (
            <p className="truncate text-xs text-[var(--color-muted)]">
              {protocolLabel(tr, source.protocol)} ·{" "}
              <span dir="ltr">{where}</span> ·{" "}
              {source.user ? (source.hasSecret ? tr("sources_saved_password") : source.user) : tr("sources_guest")}
            </p>
          )}
        </div>
        <StatusLine status={status} />
        <div className="flex flex-wrap items-center gap-1">
          {signedOut ? (
            <Button variant="primary" onClick={onSignIn}>
              <LogIn className="h-4 w-4" aria-hidden />
              {tr("cloud_sign_in")}
            </Button>
          ) : (
            <>
              <Button variant="primary" onClick={onBrowse}>
                <FolderSearch className="h-4 w-4" aria-hidden />
                {tr("sources_browse")}
              </Button>
              <Button variant="ghost" onClick={onTest} disabled={test === "busy"}>
                {test === "busy" && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
                {tr("sources_test")}
              </Button>
            </>
          )}
          {source.cloud && !signedOut && (
            <Button variant="ghost" onClick={onSignOut}>
              <LogOut className="h-4 w-4" aria-hidden />
              {tr("cloud_sign_out")}
            </Button>
          )}
          <Button variant="ghost" onClick={onEdit} aria-label={tr("sources_edit_name", { name: source.name })}>
            <Pencil className="h-4 w-4" aria-hidden />
            {tr("sources_edit")}
          </Button>
          <Button variant="danger" onClick={onRemove} aria-label={tr("sources_remove_name", { name: source.name })}>
            <Trash2 className="h-4 w-4" aria-hidden />
            {tr("sources_remove")}
          </Button>
        </div>
      </div>
      {test && test !== "busy" && <TestResult result={test} onTrust={onTrust} />}
    </li>
  );
}

function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: string }) {
  return (
    <label className="flex flex-col gap-1 text-sm">
      <span className="text-[var(--color-muted)]">{label}</span>
      {children}
      {hint && <span className="text-xs text-[var(--color-muted)]">{hint}</span>}
    </label>
  );
}

/** Whether the form of a source has what it needs. `kept`: the saved client secret is this ID's. */
export function formReady(form: SourceForm, service: CloudService | undefined, kept: boolean): boolean {
  const filled = (s?: string) => (s ?? "").trim() !== "";
  if (!filled(form.name)) return false;
  if (!isCloud(form.protocol)) return filled(form.host) && (form.protocol !== "smb" || filled(form.share));
  if (!service) return false;
  return (
    (service.key === "none" || filled(form.user)) &&
    (service.key !== "id_and_secret" || filled(form.clientSecret) || kept) &&
    (!service.appFolder || filled(form.share))
  );
}

/** As Baidu's own page names the two parts of a key. */
const BAIDU_ID = "AppKey";
const BAIDU_SECRET = "SecretKey";

/** The part of the form a cloud drive has instead of a server's address and sign-in: the key of the
 *  person's own app at the service. */
function CloudFields({
  form,
  service,
  kept,
  set,
}: {
  form: SourceForm;
  service: CloudService;
  kept: boolean;
  set: (patch: Partial<SourceForm>) => void;
}) {
  const tr = useTr();
  const baidu = service.id === "baidu";
  return (
    <>
      {service.key !== "none" && (
        <div className="flex flex-col items-start gap-1 text-sm">
          <p>{tr("cloud_own_key", { service: cloudName(service.id, tr) })}</p>
          <button
            type="button"
            className="inline-flex items-center gap-1 text-[var(--color-accent-bright)] underline"
            onClick={() => void openLink(CLOUD_KEY_GUIDE)}
          >
            <ExternalLink className="h-3.5 w-3.5" aria-hidden />
            {tr("cloud_guide")}
          </button>
        </div>
      )}
      {service.key !== "none" && (
        <Field label={baidu ? BAIDU_ID : tr("cloud_client_id")}>
          <input
            className={fieldClass}
            value={form.user ?? ""}
            onChange={(e) => set({ user: e.target.value })}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
          />
        </Field>
      )}
      {service.key === "id_and_secret" && (
        <Field label={baidu ? BAIDU_SECRET : tr("cloud_client_secret")} hint={kept ? tr("cloud_secret_kept") : undefined}>
          <input
            className={fieldClass}
            type="password"
            value={form.clientSecret ?? ""}
            onChange={(e) => set({ clientSecret: e.target.value })}
            autoComplete="off"
          />
        </Field>
      )}
      {service.appFolder && (
        <Field label={tr("cloud_app_name")} hint={tr("cloud_app_name_hint")}>
          <input
            className={fieldClass}
            value={form.share ?? ""}
            onChange={(e) => set({ share: e.target.value })}
            autoComplete="off"
            dir="auto"
          />
        </Field>
      )}
    </>
  );
}

function SourceDialog({
  source,
  start,
  services,
  onClose,
  onSaved,
}: {
  source: Source | null;
  /** A new one: what is known of it already. */
  start?: SourceForm;
  /** The cloud drives this engine knows. */
  services: readonly CloudService[];
  onClose: () => void;
  onSaved: (s: Source) => void;
}) {
  const tr = useTr();
  const [form, setForm] = useState<SourceForm>(() =>
    source
      ? {
          name: source.name,
          protocol: source.protocol,
          host: source.host,
          port: source.port || undefined,
          share: source.share,
          user: source.user,
          startPath: source.startPath,
          fromRoot: source.fromRoot,
          insecureTls: source.insecureTls,
          allowRename: source.allowRename,
        }
      : { name: "", protocol: "smb", host: "", share: "", user: "", startPath: "", ...start },
  );
  const [busy, setBusy] = useState<"" | "test" | "save" | "shares">("");
  const [result, setResult] = useState<SourceTest | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [shares, setShares] = useState<string[] | null>(null);
  const set = (patch: Partial<SourceForm>) => setForm((f) => ({ ...f, ...patch }));
  const p = form.protocol;
  const service = services.find((s) => s.id === p);
  // A client secret belongs to its client ID: with another ID typed, the engine drops the saved one.
  const kept = source !== null && source.hasSecret && (form.user ?? "").trim() === source.user;
  const ready = formReady(form, service, kept);
  // A cloud drive stays one, and a server a server: the engine keeps them apart.
  const offered = services.filter((s) => s.available || s.id === source?.protocol);
  const servers = !source || !isCloud(source.protocol);
  const clouds = !source || isCloud(source.protocol);

  const runTest = async () => {
    setBusy("test");
    setError(null);
    setResult(null);
    try {
      setResult(await testSourceForm(form, source?.id));
    } catch (e) {
      setError(e);
    } finally {
      setBusy("");
    }
  };

  const findShares = async () => {
    setBusy("shares");
    setError(null);
    try {
      setShares(await listSourceShares(form, source?.id));
    } catch (e) {
      setError(e);
    } finally {
      setBusy("");
    }
  };

  const save = async (e: FormEvent) => {
    e.preventDefault();
    if (!ready) return;
    setBusy("save");
    setError(null);
    try {
      const s = source ? await updateSource(source.id, form) : await addSource(form);
      logAction(`sources: ${source ? "changed" : "added"} ${logName(s)} (${s.protocol})`);
      onSaved(s);
    } catch (err) {
      setError(err);
      setBusy("");
    }
  };

  return (
    <Dialog title={tr(source ? "sources_form_title_edit" : "sources_form_title_add", { name: source?.name ?? "" })} onClose={onClose}>
      <form onSubmit={(e) => void save(e)} className="flex max-h-[75vh] flex-col gap-3 overflow-y-auto">
        <Field label={tr("sources_name")}>
          <input className={fieldClass} value={form.name} onChange={(e) => set({ name: e.target.value })} dir="auto" />
        </Field>
        <Field label={tr("sources_protocol")}>
          <select
            className={fieldClass}
            value={p}
            onChange={(e) => {
              const next = e.target.value as SourceProtocol;
              // A cloud drive's fields mean something else than a server's: neither carries over.
              const apart = isCloud(next) || isCloud(p);
              set({
                protocol: next,
                port: undefined,
                ...(apart ? { host: "", share: "", user: "", password: "", clientSecret: "" } : {}),
                // Named like the service, until the person says otherwise.
                ...(isCloud(next) && (form.name.trim() === "" || (isCloud(p) && form.name === cloudName(p, tr)))
                  ? { name: cloudName(next, tr) }
                  : {}),
              });
              setResult(null);
              setError(null);
            }}
          >
            {servers &&
              SOURCE_PROTOCOLS.map((x) => (
                <option key={x} value={x}>
                  {protocolLabel(tr, x)}
                </option>
              ))}
            {clouds && offered.length > 0 && (
              <optgroup label={tr("place_group_cloud")}>
                {offered.map((s) => (
                  <option key={s.id} value={s.id}>
                    {cloudName(s.id, tr)}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
        </Field>
        {service && <CloudFields form={form} service={service} kept={kept} set={set} />}
        {!isCloud(p) && (
          <>
            <Field label={tr("sources_host")}>
              <input
                className={fieldClass}
                value={form.host}
                onChange={(e) => set({ host: e.target.value })}
                placeholder={tr("sources_host_placeholder")}
                autoComplete="off"
                spellCheck={false}
                dir="ltr"
              />
            </Field>
            <Field label={tr("sources_port")}>
              <input
                className={fieldClass}
                inputMode="numeric"
                value={form.port ?? ""}
                onChange={(e) => {
                  const n = Number(e.target.value.replace(/\D/g, ""));
                  set({ port: n > 0 && n < 65536 ? n : undefined });
                }}
                placeholder={tr("sources_port_default", { port: DEFAULT_PORTS[p] })}
                dir="ltr"
              />
            </Field>
            {p === "nfs" && (
              <Field label={tr("sources_nfs_export")} hint={tr("sources_nfs_export_hint")}>
                <input
                  className={fieldClass}
                  value={form.share ?? ""}
                  onChange={(e) => set({ share: e.target.value })}
                  placeholder="/volume1/games"
                  dir="ltr"
                />
              </Field>
            )}
            {p === "smb" && (
              <Field label={tr("sources_share")}>
                <div className="flex gap-2">
                  <input
                    className={fieldClass}
                    value={form.share ?? ""}
                    onChange={(e) => set({ share: e.target.value })}
                    aria-label={tr("sources_share")}
                    list="sources-shares"
                    dir="ltr"
                  />
                  <Button onClick={() => void findShares()} disabled={!form.host.trim() || busy !== ""}>
                    {busy === "shares" && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
                    {tr("sources_list_shares")}
                  </Button>
                </div>
                {shares && (
                  <datalist id="sources-shares">
                    {shares.map((s) => (
                      <option key={s} value={s} />
                    ))}
                  </datalist>
                )}
                {/* Buttons too: the box's own list does not open in every web view, nor for a remote. */}
                {shares && shares.length > 0 && (
                  <div className="flex flex-wrap gap-1.5" data-testid="sources-shares-found">
                    {shares.map((s) => (
                      <button
                        key={s}
                        type="button"
                        className="chip min-h-8 px-3 text-xs"
                        aria-pressed={form.share === s}
                        onClick={(e) => {
                          // The label around them would press its first control too.
                          e.preventDefault();
                          set({ share: s });
                        }}
                        dir="auto"
                      >
                        {s}
                      </button>
                    ))}
                  </div>
                )}
                {shares && shares.length === 0 && (
                  <span className="text-xs text-[var(--color-muted)]">{tr("sources_no_shares")}</span>
                )}
              </Field>
            )}
            <Field
              label={tr(p === "nfs" ? "sources_nfs_ids" : "sources_user")}
              hint={p === "nfs" ? tr("sources_nfs_ids_hint") : undefined}
            >
              <input
                className={fieldClass}
                value={form.user ?? ""}
                onChange={(e) => set({ user: e.target.value })}
                autoComplete="off"
                dir="ltr"
              />
            </Field>
            {p !== "nfs" && (form.user ?? "").trim() !== "" && (
              <Field label={tr("sources_password")} hint={source?.hasSecret ? tr("sources_password_keep") : undefined}>
                <input
                  className={fieldClass}
                  type="password"
                  value={form.password ?? ""}
                  onChange={(e) => set({ password: e.target.value })}
                  autoComplete="new-password"
                />
              </Field>
            )}
            {p === "sftp" && (form.user ?? "").trim() !== "" && (
              <>
                <Field label={tr("sources_key")}>
                  <textarea
                    className={clsx(fieldClass, "min-h-20 py-2 font-mono text-xs")}
                    value={form.keyPem ?? ""}
                    onChange={(e) => set({ keyPem: e.target.value })}
                    spellCheck={false}
                    dir="ltr"
                  />
                </Field>
                {(form.keyPem ?? "").trim() !== "" && (
                  <Field label={tr("sources_key_passphrase")}>
                    <input
                      className={fieldClass}
                      type="password"
                      value={form.keyPassphrase ?? ""}
                      onChange={(e) => set({ keyPassphrase: e.target.value })}
                      autoComplete="off"
                    />
                  </Field>
                )}
              </>
            )}
          </>
        )}
        <Field label={tr("sources_start_path")}>
          <input
            className={fieldClass}
            value={form.startPath ?? ""}
            onChange={(e) => set({ startPath: e.target.value })}
            placeholder="/games"
            dir="ltr"
          />
        </Field>
        {(p === "sftp" || p === "ftp" || p === "ftps") && (
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={form.fromRoot ?? false} onChange={(e) => set({ fromRoot: e.target.checked })} />
            {tr("sources_from_root")}
          </label>
        )}
        {p === "webdavs" && (
          <label className="flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              checked={form.insecureTls ?? false}
              onChange={(e) => set({ insecureTls: e.target.checked })}
            />
            {tr("sources_insecure_tls")}
          </label>
        )}

        {!isCloud(p) && (
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              className="mt-1"
              checked={form.allowRename ?? false}
              onChange={(e) => set({ allowRename: e.target.checked })}
            />
            <span>
              {tr("sources_allow_rename")}
              <span className="block text-xs text-[var(--color-muted)]">{tr("sources_allow_rename_hint")}</span>
            </span>
          </label>
        )}

        {result && <TestResult result={result} />}
        {error !== null && (
          <p role="alert" className="whitespace-pre-line text-sm text-[var(--color-bad)]">
            {errorText(tr, error)}
          </p>
        )}

        <div className="flex flex-wrap justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          {/* A cloud drive is tried by signing in, which needs it saved. */}
          {!isCloud(p) && (
            <Button onClick={() => void runTest()} disabled={!ready || busy !== ""}>
              {busy === "test" && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
              {tr(busy === "test" ? "sources_testing" : "sources_test")}
            </Button>
          )}
          <Button type="submit" variant="primary" disabled={!ready || busy !== ""}>
            {busy === "save" && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr(isCloud(p) && source?.cloud?.signIn !== "ok" ? "cloud_sign_in" : "sources_save")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** The folder a source opens at: its start folder, else its root. */
function startOf(s: Source): string {
  const p = s.startPath.trim();
  return p ? (p.startsWith("/") ? p : `/${p}`) : "/";
}

function parentOf(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  const i = trimmed.lastIndexOf("/");
  return i <= 0 ? "/" : trimmed.slice(0, i);
}

function joinPath(dir: string, name: string): string {
  return `${dir.replace(/\/+$/, "")}/${name}`;
}

function Browser({
  source,
  addr,
  onClose,
  onNotice,
  onCloudFailed,
}: {
  source: Source;
  addr?: string;
  onClose: () => void;
  onNotice: (n: Notice) => void;
  /** A cloud drive's folder could not be read: its sign-in may have ended. */
  onCloudFailed: () => Promise<void>;
}) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const navigate = useNavigate();
  const addInstall = useInstallQueue((s) => s.add);
  const [dir, setDir] = useState(() => startOf(source));
  const [entries, setEntries] = useState<SourceEntry[] | null>(null);
  const [cursor, setCursor] = useState("");
  const [error, setError] = useState<unknown>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [sending, setSending] = useState<string | null>(null);
  const [dest, setDest] = useState("/data/pkg");
  /** Goes up on Retry: the folder is read again. */
  const [attempt, setAttempt] = useState(0);
  const seen = useRef(0);

  useEffect(() => {
    let gone = false;
    // Asked for by hand: a cloud drive's kept list is not good enough then.
    const refresh = attempt !== seen.current;
    seen.current = attempt;
    setEntries(null);
    setError(null);
    // The folder before had its own next page.
    setCursor("");
    browseSource(sourcePath(source.id, dir), undefined, { refresh })
      .then((page) => {
        if (gone) return;
        setEntries(page.entries);
        setCursor(page.nextCursor);
      })
      .catch((e: unknown) => {
        if (gone) return;
        setError(e);
        if (isCloud(source.protocol)) void onCloudFailed();
      });
    return () => {
      gone = true;
    };
  }, [source.id, source.protocol, dir, attempt, onCloudFailed]);

  // The folder on show: a next page that arrives after another folder was opened is not that
  // folder's (its names would be listed, and installed or sent, as if they were in this one).
  const shown = useRef(dir);
  useEffect(() => {
    shown.current = dir;
  }, [dir]);
  const more = async () => {
    const at = dir;
    setLoadingMore(true);
    try {
      const page = await browseSource(sourcePath(source.id, at), cursor);
      if (shown.current !== at) return;
      setEntries((prev) => [...(prev ?? []), ...page.entries]);
      setCursor(page.nextCursor);
    } catch (e) {
      if (shown.current === at) setError(e);
      if (isCloud(source.protocol)) void onCloudFailed();
    } finally {
      setLoadingMore(false);
    }
  };

  const install = (remote: string) => {
    if (!addr) return;
    addInstall(addr, "computer", [remote]);
    onNotice({ tone: "good", text: tr("sources_install_added", { name: remoteName(remote) }) });
  };

  /** Games watches this folder too: the engine keeps its folders, and the saved list Minion
   *  reads gets it as well (Games keeps the two the same). */
  const addToGames = async () => {
    const remote = sourcePath(source.id, dir);
    safeSetItem(LIBRARY_FOLDERS_KEY, JSON.stringify(uniqueFolders([...parseFolders(safeGetItem(LIBRARY_FOLDERS_KEY)), remote])));
    try {
      const saved = await getCollectionSettings();
      await putCollectionSettings({ folders: uniqueFolders([...saved.folders, remote]) });
      logAction(`sources: ${remote} added to Games`);
      void navigate(GAMES_LINK);
    } catch (e) {
      onNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  const send = async (remote: string) => {
    if (!addr) return;
    setSending(null);
    const folder = dest.trim() || "/data/pkg";
    try {
      // Something of that name is there: asked before it is replaced, as in Files.
      if ((await namesIn(addr, folder)).has(remoteName(remote))) {
        const ok = await confirm({
          title: tr("upload_replace_title", { count: 1 }),
          body: tr("upload_replace_body"),
          details: [remoteName(remote)],
          confirmLabel: tr("upload_replace"),
          danger: true,
        });
        if (!ok) return;
      }
      await sendFromSource(addr, remote, folder);
      onNotice({ tone: "good", text: tr("sources_send_started", { name: remoteName(remote) }) });
    } catch (e) {
      onNotice({ tone: "bad", text: errorText(tr, e) });
    }
  };

  return (
    <Card
      title={tr("sources_browsing", { name: source.name })}
      actions={
        <>
          <Button onClick={() => void addToGames()}>
            <LayoutGrid className="h-4 w-4" aria-hidden />
            {tr("sources_add_games")}
          </Button>
          <Button variant="ghost" onClick={onClose}>
            <X className="h-4 w-4" aria-hidden />
            {tr("sources_close_browser")}
          </Button>
        </>
      }
    >
      {dialog}
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <Button variant="ghost" onClick={() => setDir(parentOf(dir))} disabled={dir === "/"} aria-label={tr("sources_up")} title={tr("sources_up")}>
          <ArrowUp className="h-4 w-4" aria-hidden />
        </Button>
        <span className="truncate font-mono text-xs" dir="ltr">
          {dir}
        </span>
        <Button
          variant="ghost"
          className="ms-auto"
          onClick={() => setAttempt((n) => n + 1)}
          disabled={entries === null && error === null}
          aria-label={tr("refresh")}
          title={tr("refresh")}
        >
          <RefreshCw className="h-4 w-4" aria-hidden />
        </Button>
      </div>
      {!addr && <p className="mb-2 text-xs text-[var(--color-muted)]">{tr("sources_need_ps4")}</p>}
      {error !== null ? (
        <ErrorCard error={error} onRetry={() => setAttempt((n) => n + 1)} />
      ) : entries === null ? (
        <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Spinner />
          {tr("loading")}
        </p>
      ) : entries.length === 0 ? (
        <EmptyState icon={Folder} body={tr("sources_folder_empty")} />
      ) : (
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {entries.map((e) => {
            const path = joinPath(dir, e.name);
            const remote = sourcePath(source.id, path);
            const pkg = !e.isDir && isPackagePath(e.name);
            return (
              <li key={e.name} className="flex flex-wrap items-center justify-between gap-2 py-2">
                {e.isDir ? (
                  <button
                    type="button"
                    className="flex min-w-0 flex-1 items-center gap-2 text-start text-sm hover:underline"
                    onClick={() => setDir(path)}
                  >
                    <Folder className="h-4 w-4 shrink-0" aria-hidden />
                    <span className="truncate" dir="auto">
                      {e.name}
                    </span>
                  </button>
                ) : (
                  <span className="flex min-w-0 flex-1 items-center gap-2 text-sm">
                    <File className="h-4 w-4 shrink-0" aria-hidden />
                    <span className="truncate" dir="auto">
                      {e.name}
                    </span>
                    <span className="shrink-0 text-xs text-[var(--color-muted)]">{formatBytes(e.size)}</span>
                  </span>
                )}
                <div className="flex items-center gap-1">
                  {pkg && addr && (
                    <Button variant="ghost" onClick={() => install(remote)} aria-label={tr("sources_install_name", { name: e.name })}>
                      <PackagePlus className="h-4 w-4" aria-hidden />
                      {tr("sources_install")}
                    </Button>
                  )}
                  {addr && (
                    <Button variant="ghost" onClick={() => setSending(remote)} aria-label={tr("sources_send_name", { name: e.name })}>
                      <Send className="h-4 w-4" aria-hidden />
                      {tr("sources_send")}
                    </Button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
      {cursor && (
        <div className="mt-3">
          <Button onClick={() => void more()} disabled={loadingMore}>
            {loadingMore && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr("sources_more")}
          </Button>
        </div>
      )}

      {sending && (
        <Dialog title={tr("sources_send")} onClose={() => setSending(null)}>
          <div className="flex flex-col gap-3">
            <p className="text-sm" dir="auto">
              {remoteName(sending)}
            </p>
            <Field label={tr("sources_send_dest")}>
              <input className={fieldClass} value={dest} onChange={(e) => setDest(e.target.value)} dir="ltr" />
            </Field>
            <p className="text-xs text-[var(--color-muted)]">{tr("sources_send_note")}</p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button onClick={() => setSending(null)}>{tr("cancel")}</Button>
              <Button variant="primary" onClick={() => void send(sending)} disabled={!dest.trim().startsWith("/")}>
                <Send className="h-4 w-4" aria-hidden />
                {tr("sources_send")}
              </Button>
            </div>
          </div>
        </Dialog>
      )}
    </Card>
  );
}
