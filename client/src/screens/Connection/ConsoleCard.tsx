// One PS4's card on Connection: how it is at a glance, the one thing to do next when it is not
// ready, the ways to reach it, and how its helper gets there. The PS4 on show has its card open;
// another one's opens on Details.

import { useCallback, useEffect, useState, type ReactNode } from "react";
import clsx from "clsx";
import { useNavigate } from "react-router";
import { ChevronDown, ChevronRight, HardDrive, PackageX, Pencil, RefreshCw, Settings2, Trash2, Usb, UserPlus, Users } from "lucide-react";

import { acceptNewKey, EngineError, getConsoleStatus, getVolumes, modelNameKey, removeHelperFromPs4, storageSummary, type ConsoleStatus, type Volume } from "../../api/engine";
import { meshDevice } from "../../api/mesh";
import { Badge, Button, OverflowMenu, StatusDot, useConfirm } from "../../components";
import { ConsoleAway } from "../../components/ConsoleAway";
import { ConsoleNameEditor } from "../../components/ConsoleNameEditor";
import { DeviceAsks } from "../../components/DeviceAsks";
import { HelperSendButton, HelperSendStatus } from "../../components/HelperSendStatus";
import { HelperSilenceNotice } from "../../components/HelperSilenceNotice";
import { InviteSheet } from "../../components/InviteSheet";
import { PairButton } from "../../components/PairingDialog";
import { PathCheck } from "../../components/PathCheck";
import { StopHelperButton } from "../../components/StopHelper";
import { WakeSignIn } from "../../components/WakeSignIn";
import { ConsoleAvatar } from "../../layout/ConsoleAvatar";
import { hostOf } from "../../lib/addr";
import { logAction } from "../../lib/appLog";
import { errorText, explainError, type PlainError } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { usePayloadsStore } from "../../lib/payloads";
import { tempsText, useTemps } from "../../lib/useTemps";
import { compareVersions } from "../../lib/version";
import { helperStoppedByHand } from "../../state/bringUp";
import { useConsoleSettings } from "../../state/consoleSettings";
import { lightFor, recheckSoon, useConsoleRuntime } from "../../state/consoleStatus";
import { useConsolesStore, type SavedConsole } from "../../state/consoles";
import { forgetConsole } from "../../state/forgetConsole";
import { useHelperSend } from "../../state/helperSend";
import { useTr } from "../../state/lang";
import { refreshMesh, useMesh } from "../../state/mesh";
import { usePayloadPlaylists } from "../../state/payloadPlaylists";
import { useRpPairing } from "../../state/rpPairing";
import { consoleOnTailnet, useTailnet, useTailnetStore, type ConsoleOnTailnet } from "../../state/tailnet";
import { AfterRestartRow, BringUpRow, HomeRow, LoaderRow, TailscaleRow, WakeRow } from "./rows";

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

/** A long language wraps in its chip on a phone. */
const CHIP = "max-w-full !whitespace-normal";

/** Where the helper answers, in words: the home network, or Tailscale and how. */
function viaLine(at: ConsoleOnTailnet | null, addr: string): [key: string, vars: { ip: string }] {
  if (!at || at.via === "lan") return ["cs_card_via_home", { ip: hostOf(addr) }];
  const key = at.via === "direct" ? "cs_card_via_tailscale_direct" : at.via === "system" ? "cs_card_via_tailscale_system" : "cs_card_via_tailscale_relayed";
  return [key, { ip: at.ip }];
}

export function ConsoleCard({
  console: c,
  engineVersion,
  several,
  linked,
  onNeeds,
}: {
  console: SavedConsole;
  /** The helper should be this version (engine and helper ship together). */
  engineVersion?: string;
  /** More than one PS4 is on the list. */
  several: boolean;
  /** A link leads to this card: open though it is not the PS4 on show. */
  linked: boolean;
  /** Whether something is to be done before this PS4 is ready: that is the page's main button then. */
  onNeeds: (addr: string, needs: boolean) => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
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

  // Its helper has another key than before (the PS4 was reset): the person says it is theirs.
  const [accepting, setAccepting] = useState(false);
  const [acceptError, setAcceptError] = useState("");
  const acceptKey = async () => {
    setAccepting(true);
    setAcceptError("");
    logAction("accept a PS4's new key");
    try {
      await acceptNewKey(c.addr);
      await refresh();
      recheckSoon(c.addr);
    } catch (e) {
      setAcceptError(errorText(tr, e));
    } finally {
      setAccepting(false);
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
  const ready = helperUp && !needsPairing;
  const temps = useTemps(c.addr, ready);
  const [opened, setOpened] = useState(false);
  const open = selected || opened || linked;
  const at = consoleOnTailnet(useTailnet(), c.addr);
  const { paired } = useRpPairing(c.addr);
  const { state: mesh } = useMesh(c.addr);
  const allowed = ready && mesh ? mesh.devices.filter((d) => !d.blocked).length : null;

  // What it says holds while it is read again: the page's main button does not jump.
  const needs = status.state === "checking" ? null : !ready || helperOld;
  useEffect(() => {
    if (needs !== null) onNeeds(c.addr, needs);
  }, [c.addr, needs, onNeeds]);

  const [answering, setAnswering] = useState(false);
  const [askError, setAskError] = useState("");
  const answer = async (op: "allow" | "decline", id: string) => {
    setAnswering(true);
    setAskError("");
    logAction(`new device: ${op}`);
    try {
      await meshDevice(c.addr, op, id);
      await refreshMesh(c.addr);
    } catch (e) {
      setAskError(errorText(tr, e));
    } finally {
      setAnswering(false);
    }
  };
  /** Screens about the PS4 on show: this one is picked first. */
  const go = (to: string) => {
    if (!selected) select(c.addr);
    void navigate(to);
  };

  return (
    <article
      className={clsx(
        "elev-1 rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-4 sm:p-5",
        several && selected && "ring-1 ring-[var(--color-accent)]",
      )}
      aria-label={shownName}
      data-testid="console-card"
    >
      <header className="flex items-start gap-3">
        <ConsoleAvatar addr={c.addr} name={c.name || hostOf(c.addr)} size={48} />
        <div className="min-w-0 flex-1">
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
            <h2 className="truncate font-display text-lg font-semibold tracking-[-0.02em]" dir="auto">
              {shownName}
            </h2>
          )}
          <div className="mt-0.5 [overflow-wrap:anywhere] text-[var(--color-muted)]" data-testid="console-card-status">
            {status.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
            {status.state === "done" && helperUp && <StatusDot tone={needsPairing || helperOld ? "warn" : "good"} label={tr(...viaLine(at, c.addr))} />}
            {status.state === "done" && !helperUp && <StatusDot tone={resting ? "idle" : "warn"} label={tr(resting ? "v5_home_rest_mode" : "helper_not_running")} />}
            {status.state === "error" && <StatusDot tone="bad" label={tr(status.error.key, status.error.params)} />}
          </div>
        </div>
        <OverflowMenu
          ariaLabel={tr("console_tab_menu", { name: shownName })}
          items={[
            { label: tr("rename"), icon: <Pencil size={14} aria-hidden />, onSelect: () => setRenaming(true) },
            { label: tr("check_again"), icon: <RefreshCw size={14} aria-hidden />, onSelect: () => void refresh() },
            ...(ready
              ? [
                  {
                    label: tr("settings_remove_ps4u_button"),
                    icon: <PackageX size={14} aria-hidden />,
                    onSelect: () => void removeHelper(),
                    destructive: true,
                    separator: true,
                    testId: "remove-ps4upload",
                  },
                ]
              : []),
            {
              label: tr("console_forget"),
              icon: <Trash2 size={14} aria-hidden />,
              onSelect: () => void forget(),
              destructive: true,
              separator: !ready,
              testId: "console-forget",
            },
          ]}
        />
      </header>

      {status.state === "done" && (
        <div className="mt-3 flex flex-wrap items-center gap-1.5" data-testid="console-chips">
          {helperUp && (
            <Badge tone={helperOld ? "warn" : helperNewer ? "neutral" : "good"} className={CHIP}>
              {helperVersion
                ? helperOld
                  ? tr("cs_card_helper_update", { v: `v${helperVersion}` })
                  : helperNewer
                    ? tr("cs_card_helper_newer", { v: `v${helperVersion}` })
                    : tr("console_chip_helper", { version: `v${helperVersion}` })
                : tr("helper_running")}
            </Badge>
          )}
          {status.status.firmware && <Badge className={CHIP}>{tr("firmware_version", { version: status.status.firmware })}</Badge>}
          {(modelKey || status.status.model) && <Badge className={CHIP}>{modelKey ? tr(modelKey) : status.status.model}</Badge>}
          {helperUp && tempsText(tr, temps) && <Badge className={CHIP}>{tempsText(tr, temps)}</Badge>}
          {helperUp && volumes && <Storage volumes={volumes} />}
        </div>
      )}
      {several && selected && <p className="mt-2 text-xs font-medium text-[var(--color-accent-bright)]">{tr("console_in_use")}</p>}

      <div className="mt-3 flex flex-col gap-3 empty:hidden">
        {status.state === "done" && helperNewer && (
          <p className="text-xs text-[var(--color-warn)]" data-testid="helper-newer">
            {tr("helper_newer_than_app", { helper: helperVersion ?? "", app: engineVersion ?? "" })}
          </p>
        )}
        {removeNote && (
          <p role={removeNote.ok ? "status" : "alert"} className={`error-text text-sm ${removeNote.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
            {removeNote.text}
          </p>
        )}
        {ready && mesh && <DeviceAsks asks={mesh.asks} consoleName={shownName} busy={answering} onAnswer={(op, id) => void answer(op, id)} testId="console-card-ask" />}
        {askError && (
          <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
            {askError}
          </p>
        )}
        <HelperSilenceNotice addr={c.addr} />
      </div>

      {open ? (
        <>
          <div className="mt-3 flex flex-col gap-3 empty:hidden" data-testid="console-card-next">
            {needsPairing && (
              <div className="flex flex-col items-start gap-2 rounded-[var(--radius-field)] bg-[var(--color-warn-soft)] p-3 text-sm" data-testid="needs-pairing">
                <p>{tr("session_needs_pairing")}</p>
                <PairButton addr={c.addr} />
              </div>
            )}
            {status.state === "error" && status.error.key === "err_wrong_console" && (
              <div className="flex flex-col items-start gap-2 rounded-[var(--radius-field)] bg-[var(--color-warn-soft)] p-3 text-sm" data-testid="console-new-key">
                <p>{tr("console_new_key_hint")}</p>
                <Button size="sm" variant="primary" loading={accepting} onClick={() => void acceptKey()} data-testid="console-new-key-accept">
                  {tr("console_new_key_accept")}
                </Button>
                {acceptError && (
                  <p role="alert" className="error-text text-[var(--color-bad)]">
                    {acceptError}
                  </p>
                )}
              </div>
            )}
            {status.state === "error" && (
              <>
                {status.error.details && <p className="text-xs break-words text-[var(--color-muted)]">{tr("err_details", { details: status.error.details })}</p>}
                {pathNonce > 0 && <PathCheck host={c.addr} nonce={pathNonce} />}
                {status.error.key === "console_no_answer" && <ConsoleAway addr={c.addr} text={tr("console_away_hint")} main={selected} wake={paired !== false} />}
              </>
            )}
            {resting &&
              // It wakes through its Remote Play pairing: without one the press would only fail.
              (paired === false ? (
                <p className="text-sm text-[var(--color-muted)]" data-testid="console-wake-missing">
                  {tr("cs_card_wake_not_set_up")}
                </p>
              ) : (
                <WakeSignIn addr={c.addr} main={selected} />
              ))}
            {!resting && ((status.state === "done" && (!helperUp || helperOld)) || status.state === "error") && (
              <div className="flex flex-col items-start gap-2">
                {status.state === "done" && (
                  <p className="text-sm text-[var(--color-muted)]">
                    {helperOld ? tr("helper_old_hint", { version: engineVersion ?? "" }) : tr(goldhen ? "send_helper_goldhen_hint" : "send_helper_hint")}
                  </p>
                )}
                {/* One that does not answer at all is looked for first. */}
                <HelperSendButton
                  addr={c.addr}
                  name={c.name}
                  how="connection"
                  showsLoaderHelp
                  variant={status.state === "error" || playlist || !selected ? "secondary" : "primary"}
                />
              </div>
            )}
            {!resting && !(status.state === "error" && sent?.kind === "away") && <HelperSendStatus addr={c.addr} name={c.name} loaderHelp />}
            {stopped && (
              <p role="status" className="text-sm text-[var(--color-good)]">
                {tr("helper_stopped")}
              </p>
            )}
          </div>

          <Rows title={tr("cs_reach_title")}>
            <HomeRow addr={c.addr} inUse={helperUp && (!at || at.via === "lan")} />
            <TailscaleRow addr={c.addr} ready={ready} />
            <WakeRow addr={c.addr} on={status.state === "done" && !resting} />
            <AfterRestartRow addr={c.addr} ready={ready} />
          </Rows>
          <Rows title={tr("home_helper")}>
            <LoaderRow addr={c.addr} />
            <BringUpRow ps4={c} main={selected} />
          </Rows>

          <div className="mt-3 flex flex-wrap items-start gap-2 border-t border-[var(--color-border)] pt-4" data-testid="console-card-actions">
            {!selected && (
              <Button size="sm" onClick={() => select(c.addr)}>
                {tr("use_this_console")}
              </Button>
            )}
            {ready && (
              <Button size="sm" leftIcon={<UserPlus size={13} aria-hidden />} onClick={() => setInviting(true)} data-testid="consoles-invite-open">
                {tr("cs_card_invite")}
              </Button>
            )}
            {ready && (
              <StopHelperButton
                addr={c.addr}
                onStopped={() => {
                  setStopped(true);
                  void refresh();
                }}
              />
            )}
            <Button
              size="sm"
              variant="ghost"
              leftIcon={<Settings2 size={13} aria-hidden />}
              onClick={() => void navigate(`/settings?tab=ps4&console=${encodeURIComponent(c.addr)}`)}
            >
              {tr("connection_ps4_settings_open")}
            </Button>
          </div>
          <button
            type="button"
            className="mt-2 flex min-h-9 w-full items-center gap-2 rounded-[var(--radius-field)] text-start text-sm font-medium hover:text-[var(--color-accent-bright)]"
            onClick={() => go("/connection?tab=devices")}
            data-testid="consoles-devices-open"
          >
            <Users size={14} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
            <span className="min-w-0 flex-1">{tr("cs_trust_title")}</span>
            {allowed !== null && <Badge>{allowed}</Badge>}
            <ChevronRight size={14} className="shrink-0 rtl:rotate-180" aria-hidden />
          </button>
        </>
      ) : (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Button size="sm" onClick={() => select(c.addr)}>
            {tr("use_this_console")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            aria-expanded={false}
            aria-label={`${tr("cs_reach_ts_details")}: ${shownName}`}
            rightIcon={<ChevronDown size={12} aria-hidden />}
            onClick={() => setOpened(true)}
            data-testid="console-card-open"
          >
            {tr("cs_reach_ts_details")}
          </Button>
        </div>
      )}
      {dialog}
      {inviting && <InviteSheet addr={c.addr} name={shownName} onClose={() => setInviting(false)} />}
    </article>
  );
}

function Rows({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-4" aria-label={title}>
      <h3 className="text-xs font-semibold tracking-wide uppercase text-[var(--color-muted)]">{title}</h3>
      <ul className="mt-1 divide-y divide-[var(--color-border)]">{children}</ul>
    </section>
  );
}

/** Free space on the PS4's internal storage and each USB drive, a chip each. */
function Storage({ volumes }: { volumes: Volume[] }) {
  const tr = useTr();
  const { internal, usb } = storageSummary(volumes);
  const rows = [
    ...(internal ? [{ icon: HardDrive, label: tr("storage_internal"), v: internal }] : []),
    ...usb.map((v) => ({ icon: Usb, label: tr("storage_usb", { n: String(Number(v.path.slice("/mnt/usb".length)) + 1) }), v })),
  ];
  return rows.map((r) => (
    <Badge key={r.v.path} icon={r.icon} className={CHIP}>
      {r.label}: {tr("free_space", { free: formatBytes(r.v.free), total: formatBytes(r.v.total) })}
    </Badge>
  ));
}
