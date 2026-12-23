import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import clsx from "clsx";
import { Link, useSearchParams } from "react-router";
import { HardDrive, Pencil, Plus, RefreshCw, Trash2, Usb, UserPlus, Wand2, X, PackageX } from "lucide-react";
import {
  EngineError,
  getConsoleStatus,
  getVolumes,
  modelNameKey,
  removeHelperFromPs4,
  storageSummary,
  type ConsoleStatus,
  type Volume,
} from "../api/engine";
import { Badge, Button, useConfirm } from "../components";
import { BringUpPanel } from "../components/BringUpPanel";
import { GoldhenAutoRun } from "../components/GoldhenAutoRun";
import { NexhenLine } from "../components/NexhenLine";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { ConsoleNameEditor } from "../components/ConsoleNameEditor";
import { FindButton, FoundConsoles } from "../components/FoundConsoles";
import { HelperSilenceNotice } from "../components/HelperSilenceNotice";
import { InviteSheet } from "../components/InviteSheet";
import { PathCheck } from "../components/PathCheck";
import { PairButton } from "../components/PairingDialog";
import { StopHelperButton } from "../components/StopHelper";
import { FoundOnTailscale } from "../components/tailscale/FoundOnTailscale";
import { Ps4TailscaleRow } from "../components/tailscale/Ps4TailscaleRow";
import { logAction } from "../lib/appLog";
import { checkConsoleAddress } from "../lib/consoleAddress";
import { inviteAddr, parseInvite, type Invite } from "../lib/consoleInvite";
import { errorText, explainError, type PlainError } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { compareVersions } from "../lib/version";
import { useEngineVersion } from "../lib/useEngineVersion";
import { tempsText, useTemps } from "../lib/useTemps";
import { helperStoppedByHand } from "../state/bringUp";
import { useConsoleSettings } from "../state/consoleSettings";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useConsoleRuntime, lightFor } from "../state/consoleStatus";
import { useAutoScan } from "../state/discover";
import { forgetConsole } from "../state/forgetConsole";
import { useHelperSend } from "../state/helperSend";
import { ConsoleAway } from "../components/ConsoleAway";
import { HelperSendButton, HelperSendStatus } from "../components/HelperSendStatus";
import { PortFields, useHelperPort } from "../components/LoaderPortChoice";
import { LoaderHostChoice } from "../components/LoaderHostChoice";
import { WakeSignIn } from "../components/WakeSignIn";
import { usePayloadsStore } from "../lib/payloads";
import { useTr } from "../state/lang";
import { usePayloadPlaylists } from "../state/payloadPlaylists";
import { useTailnetStore } from "../state/tailnet";
import { useTvMode } from "../state/tvMode";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

export default function Connection() {
  const tr = useTr();
  const engine = useEngineVersion();
  const consoles = useConsolesStore((s) => s.consoles);
  const add = useConsolesStore((s) => s.add);
  const [guideDismissed, setGuideDismissed] = useState(() => safeGetItem(GUIDE_DISMISSED_KEY) === "1");
  const selected = useConsolesStore((s) => s.selected);
  const shown = consoles.find((c) => c.addr === selected);
  const guideShown = consoles.length === 0 && !guideDismissed;
  // An invite link opened in the app (ps4upload://console, lib/openLinks) lands here: the Add
  // card is filled in with it.
  const [params, setParams] = useSearchParams();
  const invite = useMemo(() => parseInvite(params.get("invite") ?? ""), [params]);
  const inviteDone = () => {
    if (!params.has("invite")) return;
    const next = new URLSearchParams(params);
    next.delete("invite");
    setParams(next, { replace: true });
  };
  // The console switcher leads here (layout/ConsoleSwitcher): `?console=` to that PS4's card, `?add=1`
  // to the address field. Handled once, then the address drops it.
  const root = useRef<HTMLDivElement>(null);
  const card = params.get("console");
  const adding = params.get("add") === "1";
  useEffect(() => {
    if (!card && !adding) return;
    const el = card
      ? root.current?.querySelector<HTMLElement>(`[data-console-card="${CSS.escape(card)}"]`)
      : root.current?.querySelector<HTMLElement>("#add-console input");
    el?.scrollIntoView({ block: card ? "start" : "center" });
    if (adding) el?.focus({ preventScroll: true });
    setParams(
      (p) => {
        const next = new URLSearchParams(p);
        next.delete("console");
        next.delete("add");
        return next;
      },
      { replace: true },
    );
  }, [card, adding, setParams]);

  return (
    <div ref={root} className="app-page flex flex-col gap-4">
      <PageHeader
        title={tr("nav_connection")}
        description={tr("connection_intro")}
      />

      {guideShown && (
        <FirstRunGuide
          onDismiss={() => {
            safeSetItem(GUIDE_DISMISSED_KEY, "1");
            setGuideDismissed(true);
          }}
        />
      )}

      {consoles.length > 0 && (
        <section className="flex flex-col gap-3" aria-label={tr("saved_consoles")}>
          {consoles.map((c) => (
            <div key={c.addr} data-console-card={c.addr} className="scroll-mt-4">
              <ConsoleCard console={c} engineVersion={engine.state === "up" ? engine.version : undefined} />
            </div>
          ))}
          {shown && <BringUpPanel key={shown.addr} ps4={shown} />}
        </section>
      )}

      <div id="add-console" className="grid items-start gap-4 xl:grid-cols-2">
        {/* "Set up step by step" once: in the guide while it shows, in this card after. */}
        <AddConsole
          key={invite ? `${invite.home}|${invite.tailnet}|${invite.name}` : "add"}
          onAdd={(addr, name) => {
            add(addr, name);
            inviteDone();
          }}
          guideLink={!guideShown}
          main={consoles.length === 0 && !guideShown}
          invite={invite}
        />
        <FindConsoles onAdd={add} />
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
function FirstRunGuide({ onDismiss }: { onDismiss: () => void }) {
  const tr = useTr();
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
          onClick={onDismiss}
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

function AddConsole({
  onAdd,
  guideLink,
  main,
  invite,
}: {
  onAdd: (addr: string, name?: string) => void;
  guideLink: boolean;
  /** Adding a PS4 is what this page is for now: the guide's button, or a saved PS4's, is not. */
  main: boolean;
  /** An invite link opened in the app: the card starts filled in with it. */
  invite?: Invite | null;
}) {
  const tr = useTr();
  const [addr, setAddr] = useState(() => (invite ? inviteAddr(invite) : ""));
  const [name, setName] = useState(() => invite?.name ?? "");
  // The invite's Tailscale address, kept for the PS4 once it is added.
  const [tailnet, setTailnet] = useState<string | null>(() => (invite?.home ? invite.tailnet : null));
  const [error, setError] = useState<string | null>(null);

  /** An invite link pasted in the address field fills in the card. */
  const typed = (text: string) => {
    const inv = parseInvite(text);
    if (!inv) {
      setAddr(text);
      return;
    }
    setAddr(inviteAddr(inv));
    if (inv.name && !name.trim()) setName(inv.name);
    setTailnet(inv.home ? inv.tailnet : null);
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const check = checkConsoleAddress(addr);
    if (!check.ok) {
      setError(check.reason === "empty" ? tr("addr_empty") : tr("addr_invalid"));
      return;
    }
    onAdd(check.addr, name);
    // How to reach it away from home, as the invite said.
    if (tailnet) {
      void useTailnetStore
        .getState()
        .run("remember", { host: check.addr, ip: tailnet, name })
        .catch(() => undefined);
    }
    setAddr("");
    setName("");
    setTailnet(null);
    setError(null);
  };

  return (
    <Card
      title={tr("add_console")}
      actions={
        guideLink ? (
          <Link
            to="/first-run"
            className="inline-flex min-h-7 items-center gap-2 text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
          >
            <Wand2 className="h-4 w-4" aria-hidden />
            {tr("firstrun_link")}
          </Link>
        ) : undefined
      }
    >
      {invite && (
        <p className="mb-3 text-sm text-[var(--color-accent-bright)]" role="status" data-testid="invite-received">
          {tr("cs_invite_received", { name: invite.name || tr("ps4_default_name") })}
        </p>
      )}
      {/* Side by side only when the card itself has the room (beside the sidebar on a tablet it
          has not): by the card's width, not the window's. */}
      <div className="@container">
      <form onSubmit={submit} className="flex flex-col gap-3 @md:flex-row @md:items-start" noValidate>
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("console_ip")}</span>
          <input
            className={fieldClass}
            value={addr}
            onChange={(e) => typed(e.target.value)}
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
        <Button type="submit" variant={main ? "primary" : "secondary"} className="@md:mt-6">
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

/** The PS4s on the network: looked for at once when the screen opens (not in TV mode, where the
 *  first thing is playing), and on the button. */
function FindConsoles({ onAdd }: { onAdd: (addr: string, name?: string) => void }) {
  const tr = useTr();
  useAutoScan(!useTvMode());
  return (
    <Card title={tr("find_consoles")} actions={<FindButton />}>
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("find_consoles_hint")}</p>
      <FoundConsoles onAdd={(f) => onAdd(f.addr, f.name)} />
      <FoundOnTailscale />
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
  const rename = useConsolesStore((s) => s.rename);
  const [renaming, setRenaming] = useState(false);
  const { confirm, ask, dialog } = useConfirm();
  const [status, setStatus] = useState<StatusState>({ state: "checking" });
  // "The helper is stopped" goes by itself after a moment.
  const [stopped, setStopped] = useState(false);
  useEffect(() => {
    if (!stopped) return;
    const t = setTimeout(() => setStopped(false), 6000);
    return () => clearTimeout(t);
  }, [stopped]);
  const [volumes, setVolumes] = useState<Volume[] | null>(null);
  const [inviting, setInviting] = useState(false);
  // Each check that finds no PS4 (not the quiet ones) also says which way it answers, if any.
  const [pathNonce, setPathNonce] = useState(0);

  const refresh = useCallback(async (quiet = false) => {
    if (!quiet) setStatus({ state: "checking" });
    try {
      const s = await getConsoleStatus(c.addr);
      setStatus({ state: "done", status: s });
      // Storage only from a running helper; one without the call just shows none.
      if (s.helperUp && s.paired !== false) getVolumes(c.addr).then(setVolumes, () => setVolumes(null));
      else setVolumes(null);
    } catch (e) {
      setVolumes(null);
      // The engine answered but could not reach the PS4: say so about the PS4.
      setStatus({ state: "error", error: statusError(e) });
      if (!quiet) setPathNonce((n) => n + 1);
    }
  }, [c.addr]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // The shell saw the helper come, go, or let this device in: show it here too.
  const { light } = useConsoleRuntime(c.addr);
  const shown = status.state === "done" ? lightFor(status.status) : status.state === "error" ? "down" : null;
  useEffect(() => {
    if (light !== "unknown" && shown !== null && light !== shown) void refresh(true);
    // Only when the shell's light changes: the card's own reading may be the newer one.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [light]);

  // A helper that was sent answers now: its version and drives show with it.
  const sent = useHelperSend(c.addr);
  const answered = sent?.kind === "up";
  useEffect(() => {
    if (answered) void refresh(true);
  }, [answered, refresh]);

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
    forgetConsole(c.addr);
    void useTailnetStore.getState().run("forget", { host: c.addr }).catch(() => undefined);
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
      helperStoppedByHand(c.addr);
      void refresh();
    } catch (e) {
      setRemoveNote({ ok: false, text: errorText(tr, e) });
    }
  };

  const helperUp = status.state === "done" && status.status.helperUp;
  const needsPairing = helperUp && status.state === "done" && status.status.paired === false;
  const resting = status.state === "done" && !helperUp && !!status.status.resting;
  const helperVersion = status.state === "done" ? status.status.helperVersion : undefined;
  const helperOld =
    helperUp &&
    !needsPairing &&
    !!helperVersion &&
    !!engineVersion &&
    (compareVersions(helperVersion, engineVersion) ?? 0) < 0;
  // A helper newer than this app (sent by a newer copy): the app should be updated to match.
  const helperNewer =
    helperUp &&
    !!helperVersion &&
    !!engineVersion &&
    (compareVersions(helperVersion, engineVersion) ?? 0) > 0;
  // Its bring-up playlist is chosen: Bring up PS4, below, is the one main button then.
  const { bringUpPlaylist } = useConsoleSettings(c.addr);
  const playlist = usePayloadPlaylists((s) => selected && s.playlists.some((p) => p.id === bringUpPlaylist));
  const goldhen = usePayloadsStore((s) => s.said[c.addr]?.runs === "goldhen");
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
          {helperUp && !needsPairing && (
            <Button
              variant="ghost"
              onClick={() => setInviting(true)}
              aria-label={tr("cs_card_invite")}
              title={tr("cs_card_invite")}
              data-testid="consoles-invite-open"
            >
              <UserPlus className="h-4 w-4" aria-hidden />
            </Button>
          )}
          {helperUp && !needsPairing && (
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
            <StatusDot tone={resting ? "idle" : "warn"} label={tr(resting ? "v5_home_rest_mode" : "helper_not_running")} />
          )}
          {status.state === "error" && (
            <>
              <StatusDot tone="bad" label={tr(status.error.key, status.error.params)} />
              {status.error.details && (
                <p className="text-xs break-words text-[var(--color-muted)]">
                  {tr("err_details", { details: status.error.details })}
                </p>
              )}
              {pathNonce > 0 && <PathCheck host={c.addr} nonce={pathNonce} />}
              {status.error.key === "console_no_answer" && (
                <div className="mt-2">
                  <ConsoleAway addr={c.addr} text={tr("console_away_hint")} wake />
                </div>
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

        <HelperSilenceNotice addr={c.addr} />

        {helperUp && volumes && <Storage volumes={volumes} />}

        {selected && (
          <p className="text-xs font-medium text-[var(--color-accent-bright)]">{tr("console_in_use")}</p>
        )}

        {needsPairing && (
          <div
            className="flex flex-col items-start gap-2 rounded-[var(--radius-field)] bg-[var(--color-warn-soft)] p-3 text-sm"
            data-testid="needs-pairing"
          >
            <p>{tr("session_needs_pairing")}</p>
            <PairButton addr={c.addr} />
          </div>
        )}

        <Ps4TailscaleRow addr={c.addr} ready={helperUp && !needsPairing} />

        <NexhenLine addr={c.addr} ready={helperUp && !needsPairing} />

        {goldhen && helperUp && !needsPairing && <GoldhenAutoRun addr={c.addr} folded />}

        <HelperPortRow addr={c.addr} />

        {helperUp && !needsPairing && (
          <StopHelperButton
            addr={c.addr}
            onStopped={() => {
              setStopped(true);
              void refresh();
            }}
          />
        )}

        {resting && <WakeSignIn addr={c.addr} />}
        {!resting && ((status.state === "done" && (!helperUp || helperOld)) || status.state === "error") && (
          <div className="flex flex-col items-start gap-2">
            {status.state === "done" && (
              <p className="text-sm text-[var(--color-muted)]">
                {helperOld ? tr("helper_old_hint", { version: engineVersion ?? "" }) : tr(goldhen ? "send_helper_goldhen_hint" : "send_helper_hint")}
              </p>
            )}
            {/* One that does not answer at all is looked for first. */}
            <HelperSendButton addr={c.addr} name={c.name} how="connection" showsLoaderHelp variant={status.state === "error" || playlist ? "secondary" : "primary"} />
          </div>
        )}
        {!resting && !(status.state === "error" && sent?.kind === "away") && <HelperSendStatus addr={c.addr} name={c.name} loaderHelp />}
        {stopped && (
          <p role="status" className="text-sm text-[var(--color-good)]">
            {tr("helper_stopped")}
          </p>
        )}
      </div>
      {dialog}
      {inviting && <InviteSheet addr={c.addr} name={shownName} onClose={() => setInviting(false)} />}
    </Card>
  );
}

/** How the helper gets there: what runs on the PS4, and the port it is sent to. */
function HelperPortRow({ addr }: { addr: string }) {
  const tr = useTr();
  const port = useHelperPort(addr);
  const saved = usePayloadsStore((s) => s.helperPortFor(addr));
  return (
    <details className="text-sm" data-testid="loader-port-row">
      <summary className="cursor-pointer text-[var(--color-muted)]">
        {tr("payloads_port")}: <span dir="ltr">{saved}</span>
      </summary>
      <div className="mt-2 flex flex-col gap-4">
        <LoaderHostChoice addr={addr} legend />
        <PortFields port={port} />
      </div>
    </details>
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
