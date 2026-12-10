import { useCallback, useEffect, useState, type FormEvent } from "react";
import clsx from "clsx";
import { Link } from "react-router";
import { HardDrive, KeyRound, Loader2, Pencil, Plus, RefreshCw, Search, Send, Trash2, Usb, Wand2, X, PackageX } from "lucide-react";
import {
  discoverConsoles,
  EngineError,
  getConsoleStatus,
  getVolumes,
  modelNameKey,
  pairConsole,
  removeHelperFromPs4,
  sendHelper,
  storageSummary,
  type ConsoleStatus,
  type FoundConsole,
  type Volume,
} from "../api/engine";
import { Badge, Button, useConfirm } from "../components";
import { NexhenLine } from "../components/NexhenLine";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { ConsoleNameEditor } from "../components/ConsoleNameEditor";
import { StopHelperButton } from "../components/StopHelper";
import { logAction } from "../lib/appLog";
import { track } from "../state/activity";
import { checkConsoleAddress } from "../lib/consoleAddress";
import { errorText, explainError, withDetails, type PlainError } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { rememberHostIds } from "../lib/movedConsole";
import { isPhoneApp } from "../lib/pickedFiles";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { compareVersions } from "../lib/version";
import { useEngineVersion } from "../lib/useEngineVersion";
import { tempsText, useTemps } from "../lib/useTemps";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { usePayloadsStore } from "../lib/payloads";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

export default function Connection() {
  const tr = useTr();
  const engine = useEngineVersion();
  const consoles = useConsolesStore((s) => s.consoles);
  const add = useConsolesStore((s) => s.add);

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader
        title={tr("nav_connection")}
        description={tr("connection_intro")}
        right={
          <Button
            variant="primary"
            leftIcon={<Plus className="h-4 w-4" aria-hidden />}
            onClick={() => {
              const el = document.getElementById("add-console");
              el?.scrollIntoView({ behavior: "smooth", block: "start" });
              el?.querySelector<HTMLInputElement>("input")?.focus({ preventScroll: true });
            }}
          >
            {tr("console_card_add")}
          </Button>
        }
      />

      {consoles.length === 0 && <FirstRunGuide />}

      {consoles.length > 0 && (
        <section className="flex flex-col gap-3" aria-label={tr("saved_consoles")}>
          {consoles.map((c) => (
            <ConsoleCard key={c.addr} console={c} engineVersion={engine.state === "up" ? engine.version : undefined} />
          ))}
        </section>
      )}

      <div id="add-console" className="grid items-start gap-4 xl:grid-cols-2">
        <AddConsole onAdd={add} />
        <FindConsoles onAdd={add} saved={consoles} />
      </div>

      <Card title={tr("engine_title")}>
        {engine.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
        {engine.state === "up" && (
          <StatusDot
            tone="good"
            label={
              engine.version
                ? tr("engine_running_version", { version: engine.version })
                : tr("engine_running")
            }
          />
        )}
        {engine.state === "down" && (
          <div className="flex flex-col gap-1">
            <StatusDot tone="bad" label={tr("engine_down")} />
            <p className="text-sm text-[var(--color-muted)]">{tr("engine_down_hint")}</p>
          </div>
        )}
      </Card>

    </div>
  );
}

const GUIDE_DISMISSED_KEY = "ps4upload.firstRunGuideDismissed.v1";

/** Four steps for someone who has not added a PS4 yet. Hidden once one is added, or dismissed. */
function FirstRunGuide() {
  const tr = useTr();
  const [dismissed, setDismissed] = useState(() => safeGetItem(GUIDE_DISMISSED_KEY) === "1");
  if (dismissed) return null;
  const steps = [
    tr("guide_step_jailbreak"),
    tr("guide_step_loader"),
    tr("guide_step_add", { find: tr("find_consoles") }),
    tr("guide_step_send", { send: tr("send_helper"), status: tr("helper_running") }),
  ];
  return (
    <Card
      title={tr("guide_title")}
      actions={
        <Button
          variant="ghost"
          onClick={() => {
            safeSetItem(GUIDE_DISMISSED_KEY, "1");
            setDismissed(true);
          }}
          aria-label={tr("dismiss")}
          title={tr("dismiss")}
        >
          <X className="h-4 w-4" aria-hidden />
        </Button>
      }
    >
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("firstrun_link_hint")}</p>
      <Link
        to="/first-run"
        className="mb-4 inline-flex min-h-9 items-center gap-2 rounded-[var(--radius-control)] bg-[image:var(--accent-fill)] px-4 text-sm font-medium text-[var(--color-accent-contrast)]"
      >
        <Wand2 className="h-4 w-4" aria-hidden />
        {tr("firstrun_link")}
      </Link>
      <ol className="flex flex-col gap-2 text-sm">
        {steps.map((text, i) => (
          <li key={i} className="flex gap-3">
            <span
              className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-[var(--color-surface)] text-xs font-semibold"
              aria-hidden
            >
              {i + 1}
            </span>
            <span className="pt-0.5">{text}</span>
          </li>
        ))}
      </ol>
    </Card>
  );
}

function AddConsole({ onAdd }: { onAdd: (addr: string, name?: string) => void }) {
  const tr = useTr();
  const [addr, setAddr] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const check = checkConsoleAddress(addr);
    if (!check.ok) {
      setError(check.reason === "empty" ? tr("addr_empty") : tr("addr_invalid"));
      return;
    }
    onAdd(check.addr, name);
    setAddr("");
    setName("");
    setError(null);
  };

  return (
    <Card
      title={tr("add_console")}
      actions={
        <Link
          to="/first-run"
          className="inline-flex items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
        >
          <Wand2 className="h-4 w-4" aria-hidden />
          {tr("firstrun_link")}
        </Link>
      }
    >
      {/* Side by side only when the card itself has the room (beside the sidebar on a tablet it
          has not): by the card's width, not the window's. */}
      <div className="@container">
      <form onSubmit={submit} className="flex flex-col gap-3 @md:flex-row @md:items-start" noValidate>
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("console_ip")}</span>
          <input
            className={fieldClass}
            value={addr}
            onChange={(e) => setAddr(e.target.value)}
            placeholder="192.168.1.50"
            inputMode="url"
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? "add-console-error" : undefined}
            dir="ltr"
          />
        </label>
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("console_name_optional")}</span>
          <input
            className={fieldClass}
            value={name}
            onChange={(e) => setName(e.target.value)}
            maxLength={40}
          />
        </label>
        <Button type="submit" variant="primary" className="@md:mt-6">
          <Plus className="h-4 w-4" aria-hidden />
          {tr("add")}
        </Button>
      </form>
      </div>
      {error && (
        <p id="add-console-error" role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </Card>
  );
}

/** The iPhone or iPad app: there, finding a PS4 needs the Local Network permission. */
function isApplePhoneApp(): boolean {
  return isPhoneApp() && !/Android/i.test(navigator.userAgent);
}

function FindConsoles({
  onAdd,
  saved,
}: {
  onAdd: (addr: string, name?: string) => void;
  saved: SavedConsole[];
}) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState<FoundConsole[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const find = async () => {
    setBusy(true);
    setError(null);
    try {
      const found = await discoverConsoles();
      // Which ID each saved PS4 has, so a later move to another address is recognised.
      rememberHostIds(found, useConsolesStore.getState().consoles.map((c) => c.addr));
      setFound(found);
    } catch (e) {
      setFound(null);
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      title={tr("find_consoles")}
      actions={
        <Button onClick={find} disabled={busy}>
          {busy ? (
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          ) : (
            <Search className="h-4 w-4" aria-hidden />
          )}
          {busy ? tr("finding") : tr("find_consoles")}
        </Button>
      }
    >
      <p className="text-sm text-[var(--color-muted)]">{tr("find_consoles_hint")}</p>
      {error && <p className="mt-2 text-sm text-[var(--color-bad)]">{error}</p>}
      {found && found.length === 0 && (
        <>
          <p className="mt-2 text-sm">{tr("found_none")}</p>
          {isApplePhoneApp() && <p className="mt-1 text-sm text-[var(--color-muted)]">{tr("found_none_ios")}</p>}
        </>
      )}
      {found && found.length > 0 && (
        <ul className="mt-3 flex flex-col gap-2">
          {found.map((f) => {
            const already = saved.some((s) => s.addr === f.addr);
            return (
              <li
                key={f.addr}
                className="flex items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface)] px-3 py-2"
              >
                <span className="min-w-0 truncate text-sm">
                  {f.name ? `${f.name} · ` : ""}
                  <span className="font-mono" dir="ltr">
                    {f.addr}
                  </span>
                </span>
                <Button
                  variant="ghost"
                  disabled={already}
                  onClick={() => onAdd(f.addr, f.name)}
                >
                  {already ? tr("added") : tr("add")}
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}

/** Why the status call failed: the engine answered but the PS4 did not is "no answer from this
 *  PS4", unless the engine said something more precise (not paired, another console...). */
function statusError(e: unknown): PlainError {
  const p = explainError(e);
  if (
    e instanceof EngineError &&
    e.kind === "http" &&
    (p.key === "err_console_unreachable" || p.key === "err_request_failed")
  ) {
    return { ...p, key: "console_no_answer" };
  }
  return p;
}

type StatusState =
  | { state: "checking" }
  | { state: "done"; status: ConsoleStatus }
  | { state: "error"; error: PlainError };

function ConsoleCard({
  console: c,
  engineVersion,
}: {
  console: SavedConsole;
  /** The helper should be this version (engine and helper ship together). */
  engineVersion?: string;
}) {
  const tr = useTr();
  const selected = useConsolesStore((s) => s.selected === c.addr);
  const select = useConsolesStore((s) => s.select);
  const remove = useConsolesStore((s) => s.remove);
  const rename = useConsolesStore((s) => s.rename);
  const [renaming, setRenaming] = useState(false);
  const { confirm, ask, dialog } = useConfirm();
  const [status, setStatus] = useState<StatusState>({ state: "checking" });
  const [sending, setSending] = useState(false);
  const [sendResult, setSendResult] = useState<{ ok: boolean; text: string } | null>(null);
  // "Helper sent" (and other successes) go by themselves after a moment; an error stays.
  useEffect(() => {
    if (!sendResult?.ok) return;
    const t = setTimeout(() => setSendResult(null), 6000);
    return () => clearTimeout(t);
  }, [sendResult]);
  const [volumes, setVolumes] = useState<Volume[] | null>(null);

  const refresh = useCallback(async () => {
    setStatus({ state: "checking" });
    try {
      const s = await getConsoleStatus(c.addr);
      setStatus({ state: "done", status: s });
      // Storage only from a running helper; one without the call just shows none.
      if (s.helperUp) getVolumes(c.addr).then(setVolumes, () => setVolumes(null));
      else setVolumes(null);
    } catch (e) {
      setVolumes(null);
      // The engine answered but could not reach the PS4: say so about the PS4.
      setStatus({ state: "error", error: statusError(e) });
    }
  }, [c.addr]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const send = async () => {
    setSending(true);
    setSendResult(null);
    try {
      await track("helper", c.name || c.addr, { addr: c.addr }, () =>
        sendHelper(c.addr, undefined, usePayloadsStore.getState().portFor(c.addr)),
      );
      logAction("send helper");
      setSendResult({ ok: true, text: tr("helper_sent") });
      // The helper needs a few seconds to start before it answers.
      setTimeout(() => void refresh(), 5000);
    } catch (e) {
      // The loader's or the engine's own words, after ours.
      setSendResult({
        ok: false,
        text:
          e instanceof EngineError && e.kind === "unreachable"
            ? errorText(tr, e)
            : withDetails(tr, "send_failed", e),
      });
    } finally {
      setSending(false);
    }
  };

  const shownName = c.name || tr("ps4_default_name");
  const forget = async () => {
    const ok = await confirm({
      title: tr("console_forget_title", { name: shownName }),
      body: tr("console_forget_body"),
      danger: true,
      confirmLabel: tr("console_forget"),
    });
    if (!ok) return;
    logAction("forget a saved PS4");
    remove(c.addr);
  };

  // Remove PS4Upload from this PS4: its own files (never the pairing keys; the sign-in backup
  // unless asked), then the helper stops.
  const [removeNote, setRemoveNote] = useState<{ ok: boolean; text: string } | null>(null);
  const removeHelper = async () => {
    const r = await ask({
      title: tr("remove_ps4u_title", { name: shownName }),
      body: tr("remove_ps4u_body"),
      danger: true,
      confirmLabel: tr("remove_ps4u_go"),
      checkbox: { label: tr("remove_ps4u_drop_np"), initial: false },
    });
    if (!r.confirmed) return;
    logAction("remove PS4Upload from a PS4");
    setRemoveNote(null);
    try {
      const res = await removeHelperFromPs4(c.addr, !r.checked);
      setRemoveNote(
        res.failed > 0
          ? { ok: false, text: tr("remove_ps4u_partly", { removed: res.removed, failed: res.failed }) }
          : { ok: true, text: tr("remove_ps4u_done", { removed: res.removed }) },
      );
      void refresh();
    } catch (e) {
      setRemoveNote({ ok: false, text: errorText(tr, e) });
    }
  };

  const helperUp = status.state === "done" && status.status.helperUp;
  const needsPairing = helperUp && status.state === "done" && status.status.paired === false;
  const helperVersion = status.state === "done" ? status.status.helperVersion : undefined;
  const helperOld =
    helperUp &&
    !!helperVersion &&
    !!engineVersion &&
    (compareVersions(helperVersion, engineVersion) ?? 0) < 0;
  // A helper newer than this app (sent by a newer copy): the app should be updated to match.
  const helperNewer =
    helperUp &&
    !!helperVersion &&
    !!engineVersion &&
    (compareVersions(helperVersion, engineVersion) ?? 0) > 0;
  const modelKey = status.state === "done" ? modelNameKey(status.status.model) : undefined;
  const temps = useTemps(c.addr, helperUp && !needsPairing);
  return (
    <Card
      className={clsx(selected && "ring-1 ring-[var(--color-accent)]")}
      title={
        <span className="flex flex-wrap items-center gap-2">
          {renaming ? (
            <ConsoleNameEditor
              name={c.name ?? ""}
              onSave={(name) => {
                rename(c.addr, name);
                setRenaming(false);
              }}
              onCancel={() => setRenaming(false)}
            />
          ) : (
            <>
              <span dir="auto">{shownName}</span>
              <button
                type="button"
                onClick={() => setRenaming(true)}
                aria-label={tr("rename_name", { name: shownName })}
                title={tr("rename_name", { name: shownName })}
                className="grid h-7 w-7 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-2)] hover:text-[var(--color-text)]"
              >
                <Pencil className="h-3.5 w-3.5" aria-hidden />
              </button>
            </>
          )}
          <span className="font-mono text-sm font-normal text-[var(--color-muted)]" dir="ltr">
            {c.addr}
          </span>
        </span>
      }
      actions={
        <>
          {!selected && (
            <Button variant="ghost" onClick={() => select(c.addr)}>
              {tr("use_this_console")}
            </Button>
          )}
          <Button
            variant="ghost"
            onClick={() => void refresh()}
            aria-label={tr("check_again")}
            title={tr("check_again")}
          >
            <RefreshCw className="h-4 w-4" aria-hidden />
          </Button>
          {helperUp && (
            <Button
              variant="ghost"
              onClick={() => void removeHelper()}
              aria-label={tr("remove_ps4u_title", { name: shownName })}
              title={tr("remove_ps4u_title", { name: shownName })}
              data-testid="remove-ps4upload"
            >
              <PackageX className="h-4 w-4" aria-hidden />
            </Button>
          )}
          <Button
            variant="danger"
            onClick={() => void forget()}
            aria-label={tr("console_forget_title", { name: shownName })}
            title={tr("console_forget")}
          >
            <Trash2 className="h-4 w-4" aria-hidden />
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        {removeNote && (
          <p role={removeNote.ok ? "status" : "alert"} className={`error-text text-sm ${removeNote.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
            {removeNote.text}
          </p>
        )}
        <div className="flex flex-col gap-1">
          {status.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
          {status.state === "done" && helperUp && !helperOld && (
            <StatusDot
              tone={needsPairing ? "warn" : "good"}
              label={
                helperVersion
                  ? tr("helper_running_version", { version: helperVersion })
                  : tr("helper_running")
              }
            />
          )}
          {status.state === "done" && helperOld && (
            <StatusDot tone="warn" label={tr("helper_old", { version: helperVersion ?? "" })} />
          )}
          {status.state === "done" && helperNewer && (
            <p className="text-xs text-[var(--color-warn)]" data-testid="helper-newer">
              {tr("helper_newer_than_app", { helper: helperVersion ?? "", app: engineVersion ?? "" })}
            </p>
          )}
          {status.state === "done" && !helperUp && (
            <StatusDot tone="warn" label={tr("helper_not_running")} />
          )}
          {status.state === "error" && (
            <>
              <StatusDot tone="bad" label={tr(status.error.key, status.error.params)} />
              {status.error.details && (
                <p className="text-xs break-words text-[var(--color-muted)]">
                  {tr("err_details", { details: status.error.details })}
                </p>
              )}
            </>
          )}
          {status.state === "done" && (
            <div className="flex flex-wrap items-center gap-1.5 pt-1" data-testid="console-chips">
              {helperUp && helperVersion && (
                <Badge tone={helperOld ? "warn" : "good"} size="sm">
                  {helperOld ? tr("helper_old", { version: helperVersion }) : tr("console_chip_helper", { version: `v${helperVersion}` })}
                </Badge>
              )}
              {status.status.firmware && <Badge size="sm">{tr("firmware_version", { version: status.status.firmware })}</Badge>}
              {(modelKey || status.status.model) && <Badge size="sm">{modelKey ? tr(modelKey) : status.status.model}</Badge>}
              {helperUp && tempsText(tr, temps) && <Badge size="sm">{tempsText(tr, temps)}</Badge>}
            </div>
          )}
        </div>

        {helperUp && volumes && <Storage volumes={volumes} />}

        {selected && (
          <p className="text-xs font-medium text-[var(--color-accent-bright)]">{tr("console_in_use")}</p>
        )}

        {needsPairing && <PairForm addr={c.addr} onPaired={() => void refresh()} />}

        <NexhenLine addr={c.addr} ready={helperUp && !needsPairing} />

        {helperUp && !needsPairing && (
          <StopHelperButton
            addr={c.addr}
            onStopped={() => {
              setSendResult({ ok: true, text: tr("helper_stopped") });
              void refresh();
            }}
          />
        )}

        {status.state !== "checking" && (!helperUp || helperOld) && (
          <div className="flex flex-col gap-2">
            <p className="text-sm text-[var(--color-muted)]">
              {helperOld ? tr("helper_old_hint", { version: engineVersion ?? "" }) : tr("send_helper_hint")}
            </p>
            <div>
              <Button variant="primary" onClick={send} disabled={sending}>
                {sending ? (
                  <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                ) : (
                  <Send className="h-4 w-4" aria-hidden />
                )}
                {sending ? tr("sending_helper") : tr("send_helper")}
              </Button>
            </div>
          </div>
        )}
        {sendResult && (
          <p
            role="status"
            className={clsx(
              "text-sm",
              sendResult.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]",
            )}
          >
            {sendResult.text}
          </p>
        )}
      </div>
      {dialog}
    </Card>
  );
}

/** Free space on the PS4's internal storage and each USB drive. */
function Storage({ volumes }: { volumes: Volume[] }) {
  const tr = useTr();
  const { internal, usb } = storageSummary(volumes);
  const rows = [
    ...(internal ? [{ usb: false, label: tr("storage_internal"), v: internal }] : []),
    ...usb.map((v) => ({
      usb: true,
      label: tr("storage_usb", { n: String(Number(v.path.slice("/mnt/usb".length)) + 1) }),
      v,
    })),
  ];
  if (rows.length === 0) return null;
  return (
    <ul className="flex flex-col gap-1 text-sm" aria-label={tr("storage")}>
      {rows.map((r) => {
        const Icon = r.usb ? Usb : HardDrive;
        return (
          <li key={r.v.path} className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
            <Icon className="h-4 w-4 text-[var(--color-muted)]" aria-hidden />
            <span>{r.label}</span>
            <span className="text-[var(--color-muted)]">
              {tr("free_space", { free: formatBytes(r.v.free), total: formatBytes(r.v.total) })}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

/** The helper runs but this engine didn't send it: the PS4 shows a code on the TV to type here. */
function PairForm({ addr, onPaired }: { addr: string; onPaired: () => void }) {
  const tr = useTr();
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = code.trim();
    if (!trimmed) {
      setError(tr("pair_code_empty"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await pairConsole(addr, trimmed);
      logAction("paired");
      setCode("");
      onPaired();
    } catch (err) {
      setError(errorText(tr, err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      onSubmit={(e) => void submit(e)}
      className="flex flex-col gap-2 rounded-[var(--radius-field)] bg-[var(--color-warn-soft)] p-3"
      noValidate
    >
      <p className="text-sm font-medium">{tr("pair_title")}</p>
      <p className="text-sm text-[var(--color-muted)]">{tr("pair_hint")}</p>
      <div className="flex flex-col gap-2 sm:flex-row">
        <input
          className={clsx(fieldClass, "font-mono tracking-widest sm:max-w-48")}
          value={code}
          onChange={(e) => setCode(e.target.value)}
          aria-label={tr("pair_code")}
          placeholder={tr("pair_code")}
          inputMode="numeric"
          autoComplete="one-time-code"
          maxLength={16}
          dir="ltr"
        />
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? (
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          ) : (
            <KeyRound className="h-4 w-4" aria-hidden />
          )}
          {tr("pair")}
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </form>
  );
}
