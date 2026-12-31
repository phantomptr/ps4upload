// The lines of a PS4's card on Connection (ConsoleCard): the ways to reach it, and how its helper
// gets there. Nothing is asked of the PS4 until one of their buttons is pressed.

import { useEffect, useState, type FormEvent } from "react";
import { useNavigate } from "react-router";
import { Check, CheckCircle2, Globe, Home as HomeIcon, Pencil, Power, RotateCw, Send, X, Zap } from "lucide-react";

import { tailnetStatus, type TailnetStatus } from "../../api/tailnet";
import { Button, ErrorCard } from "../../components";
import { GoldhenAutoRun } from "../../components/GoldhenAutoRun";
import { HOST_NAMES, LoaderHostChoice } from "../../components/LoaderHostChoice";
import { PortFields, useHelperPort } from "../../components/LoaderPortChoice";
import { NexhenView, useNexhen } from "../../components/NexhenLine";
import { Spinner } from "../../components/Spinner";
import { Ps4Tailscale } from "../../components/tailscale/Ps4Tailscale";
import { switchTo, useMovedStore } from "../../layout/MovedConsoleBanner";
import { hostOf } from "../../lib/addr";
import { checkConsoleAddress } from "../../lib/consoleAddress";
import { isTailnetIp } from "../../lib/consoleInvite";
import { errorText } from "../../lib/errorText";
import { usePayloadsStore } from "../../lib/payloads";
import { isTauriEnv } from "../../lib/tauriEnv";
import { bringUp, useBringUp } from "../../state/bringUp";
import { useConsoleSettings } from "../../state/consoleSettings";
import { useConsolesStore, type SavedConsole } from "../../state/consoles";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";
import { usePayloadPlaylists } from "../../state/payloadPlaylists";
import { useRpPairing } from "../../state/rpPairing";
import { selectAndGo } from "../../state/selectAndGo";
import { consoleOnTailnet, useTailnet } from "../../state/tailnet";
import { AutoBringUpToggle } from "../Settings/ConsoleBringUp";
import { FoldRow, ReachRow } from "./ReachRow";

/** Its address on the home network. Edit moves everything kept for this PS4 along (switchTo). */
export function HomeRow({ addr, inUse }: { addr: string; inUse: boolean }) {
  const tr = useTr();
  /** Added at its Tailscale address: no home one yet. */
  const unknown = isTailnetIp(addr);
  const [draft, setDraft] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const moving = useMovedStore((s) => s.moving);
  const moveError = useMovedStore((s) => s.error);
  const close = () => {
    setDraft(null);
    setProblem(null);
  };
  const save = async (e: FormEvent) => {
    e.preventDefault();
    const check = checkConsoleAddress(draft ?? "");
    if (!check.ok) return setProblem(tr(check.reason === "empty" ? "addr_empty" : "addr_invalid"));
    if (check.addr === addr) return close();
    if (useConsolesStore.getState().consoles.some((c) => c.addr === check.addr)) return setProblem(tr("cs_home_taken"));
    setProblem(null);
    // Once it is moved, the card for the new address takes this one's place.
    await switchTo(addr, check.addr);
  };
  const editing = draft !== null;
  return (
    <ReachRow
      inUse={inUse && !unknown && !editing}
      icon={<HomeIcon size={15} />}
      label={tr("cs_reach_home")}
      testId="consoles-reach-home"
      value={
        editing ? (
          <form className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5" onSubmit={(e) => void save(e)} noValidate>
            <input
              className="min-h-10 min-w-0 flex-1 basis-32 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 font-mono text-sm"
              value={draft}
              autoFocus
              onChange={(e) => setDraft(e.target.value)}
              placeholder="192.168.1.50"
              inputMode="url"
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              dir="ltr"
              aria-label={tr("console_ip")}
              aria-invalid={problem ? true : undefined}
              data-testid="consoles-home-input"
            />
            <Button type="submit" size="sm" variant="secondary" loading={moving} leftIcon={<Check size={13} aria-hidden />}>
              {tr("save")}
            </Button>
            <Button size="sm" variant="ghost" aria-label={tr("cancel")} title={tr("cancel")} disabled={moving} onClick={close}>
              <X size={13} aria-hidden />
            </Button>
          </form>
        ) : unknown ? (
          <span className="text-[var(--color-muted)]">{tr("cs_reach_home_unknown")}</span>
        ) : (
          <span className="font-mono" dir="ltr">
            {hostOf(addr)}
          </span>
        )
      }
      note={
        editing && (problem || moveError !== null) ? (
          <span role="alert" className="error-text text-[var(--color-bad)]">
            {problem ?? errorText(tr, moveError)}
          </span>
        ) : (
          tr(unknown ? "cs_reach_home_unknown_note" : "cs_reach_home_note")
        )
      }
      control={
        editing ? null : (
          <Button
            size="sm"
            variant="ghost"
            leftIcon={<Pencil size={12} aria-hidden />}
            aria-label={`${tr("cs_reach_edit")}: ${tr("cs_reach_home")}`}
            onClick={() => setDraft(unknown ? "" : hostOf(addr))}
            data-testid="consoles-home-edit"
          >
            {tr("cs_reach_edit")}
          </Button>
        )
      }
    />
  );
}

/** Tailscale on this PS4. Its helper knows whether it is set up; without it, what this device knows. */
export function TailscaleRow({ addr, ready }: { addr: string; ready: boolean }) {
  const tr = useTr();
  const at = consoleOnTailnet(useTailnet(), addr);
  const [own, setOwn] = useState<TailnetStatus | null>(null);
  useEffect(() => {
    if (!ready) return;
    let gone = false;
    // An older helper has no Tailscale: the line then says what this device knows.
    tailnetStatus(addr).then(
      (s) => !gone && setOwn(s),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr, ready]);
  const st = ready ? own : null;
  const ip = (st?.state === "running" && st.ip) || at?.ip || (isTailnetIp(addr) ? hostOf(addr) : "");
  const isSetUp = !!ip || !!st?.enabled || !!st?.signed_in;
  const row = {
    icon: <Globe size={15} />,
    label: tr("cs_reach_tailscale"),
    testId: "consoles-reach-tailscale",
    value: ip ? (
      <span className="font-mono" dir="ltr">
        {ip}
      </span>
    ) : (
      <span className="text-[var(--color-muted)]">{tr(st?.enabled ? "cs_reach_ts_connecting" : st?.signed_in ? "transfer_paused" : "cs_reach_ts_off")}</span>
    ),
    note: isSetUp ? undefined : tr("cs_reach_ts_hint"),
    inUse: !!at && at.via !== "lan",
  };
  // Its helper sets it up: nothing to open while that does not answer.
  if (!ready) return <ReachRow {...row} />;
  return (
    <FoldRow {...row} isSetUp={isSetUp}>
      <Ps4Tailscale host={addr} onStatus={setOwn} />
    </FoldRow>
  );
}

/** Waking it from rest mode: it goes through the Remote Play pairing, which Play makes. */
export function WakeRow({ addr, on }: { addr: string; on: boolean }) {
  const tr = useTr();
  const navigate = useNavigate();
  const { paired } = useRpPairing(addr);
  return (
    <ReachRow
      icon={<Power size={15} />}
      label={tr("cs_wake_label")}
      testId="consoles-wake-row"
      value={
        paired ? (
          tr("power_wake_signin_ready")
        ) : (
          <span className="text-[var(--color-muted)]">{tr(paired === null ? "checking" : "cs_reach_ts_off")}</span>
        )
      }
      note={paired ? tr("np_untested") : tr(on ? "cs_wake_hint" : "cs_wake_needs_on")}
      control={
        <Button
          size="sm"
          variant="ghost"
          aria-label={`${tr(paired ? "cs_reach_ts_details" : "cs_reach_ts_set_up")}: ${tr("cs_wake_label")}`}
          onClick={() => {
            // Play sets up the PS4 on show.
            selectAndGo(addr, "/play/setup", navigate);
          }}
          data-testid="consoles-wake-setup"
        >
          {tr(paired ? "cs_reach_ts_details" : "cs_reach_ts_set_up")}
        </Button>
      }
    />
  );
}

export type AfterRestart = "itself" | "app" | "you";

/** Who starts the helper after a restart: the PS4 (nexHEN), this app (only where that was switched
 *  on, and only the installed app can), or the person. */
export function afterRestart(i: { atBoot: boolean; tauri: boolean; bringUp: boolean }): AfterRestart {
  if (i.atBoot) return "itself";
  return i.tauri && i.bringUp ? "app" : "you";
}

/** What brings the helper back when the PS4 restarts, and the ways to have that go by itself. */
export function AfterRestartRow({ addr, ready }: { addr: string; ready: boolean }) {
  const tr = useTr();
  const nexhen = useNexhen(addr, ready);
  const { autoBringUp } = useConsoleSettings(addr);
  const goldhen = usePayloadsStore((s) => s.said[addr]?.runs === "goldhen");
  const who = afterRestart({ atBoot: !!nexhen.state?.autoload, tauri: isTauriEnv(), bringUp: autoBringUp });
  return (
    <FoldRow
      icon={<RotateCw size={15} />}
      label={tr("cs_restart_label")}
      testId="consoles-restart-row"
      value={tr(who === "itself" ? "cs_restart_itself" : who === "app" ? "cs_restart_app" : "cs_restart_you")}
      note={tr(who === "itself" ? "cs_restart_itself_note" : who === "app" ? "cs_restart_app_note" : "cs_restart_you_note")}
      isSetUp={who !== "you"}
    >
      {nexhen.state?.installed ? <NexhenView nexhen={nexhen} /> : <LoaderHostChoice addr={addr} legend />}
      {goldhen && ready && <GoldhenAutoRun addr={addr} />}
      {isTauriEnv() && <AutoBringUpToggle addr={addr} hint={`${tr("auto_bringup_hint")} ${tr("np_untested")}`} />}
    </FoldRow>
  );
}

/** How the helper gets there: what runs on the PS4, and the port it is sent to. */
export function LoaderRow({ addr }: { addr: string }) {
  const tr = useTr();
  const port = useHelperPort(addr);
  const saved = usePayloadsStore((s) => s.helperPortFor(addr));
  const runs = usePayloadsStore((s) => s.said[addr]?.runs);
  return (
    <FoldRow
      icon={<Send size={15} />}
      label={tr("payloads_port")}
      testId="loader-port-row"
      value={
        <span dir="ltr">
          {saved}
          {runs ? ` · ${HOST_NAMES[runs]}` : ""}
        </span>
      }
      action={tr("cs_reach_edit")}
    >
      <LoaderHostChoice addr={addr} legend />
      <PortFields port={port} />
    </FoldRow>
  );
}

/** Quick bring-up: one press runs the PS4's bring-up playlist and sends the helper (state/bringUp);
 *  the playlist on connect follows when the helper answers. */
export function BringUpRow({ ps4, main }: { ps4: SavedConsole; /** This card has the page's main button. */ main: boolean }) {
  const tr = useTr();
  const status = useBringUp((s) => s.byAddr[ps4.addr]);
  const id = useConsoleSettings(ps4.addr).bringUpPlaylist;
  const playlist = usePayloadPlaylists((s) => s.playlists.find((p) => p.id === id));
  const { light } = useConsoleRuntime(ps4.addr);
  const running = status?.kind === "running";
  return (
    <ReachRow
      icon={<Zap size={15} />}
      label={tr("bringup_title")}
      testId="bring-up"
      value={playlist ? tr("bringup_chain_with", { name: playlist.name }) : tr("bringup_chain_helper_only")}
      note={tr("bringup_desc")}
      control={
        <Button
          // Without a playlist it does what Send helper does, and that is the main button.
          variant={main && playlist && light === "idle" ? "primary" : "ghost"}
          size="sm"
          loading={running}
          onClick={() => void bringUp(ps4.addr, ps4.name)}
        >
          {tr("bringup_run")}
        </Button>
      }
    >
      {status && (
        <div role="status">
          {status.kind === "failed" ? (
            <ErrorCard title={tr("bringup_failed_title")} words={status.error} />
          ) : (
            <p className="flex items-center gap-2 text-xs">
              {status.kind === "done" ? <CheckCircle2 size={14} className="shrink-0 text-[var(--color-good)]" aria-hidden /> : <Spinner size={14} tone="accent" />}
              {status.kind === "done" ? tr("bringup_done") : status.phase === "playlist" ? tr("bringup_phase_prehelper", { name: status.name }) : tr("bringup_phase_helper")}
            </p>
          )}
        </div>
      )}
    </ReachRow>
  );
}
