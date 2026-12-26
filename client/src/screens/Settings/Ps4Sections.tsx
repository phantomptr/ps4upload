/** The bodies of Settings › This PS4's own sections (screens/Settings/index.tsx). */
import { useState } from "react";
import { ArrowRight, Cable, Trash2 } from "lucide-react";
import { useNavigate } from "react-router";
import { removeHelperFromPs4 } from "../../api/engine";
import { Button, Callout, Toggle, useConfirm } from "../../components";
import { NexhenLine } from "../../components/NexhenLine";
import { KeepPs4AwakeSettings } from "../../components/settings/KeepPs4AwakeSettings";
import { Ps4Tailscale } from "../../components/tailscale/Ps4Tailscale";
import { logAction } from "../../lib/appLog";
import { errorText } from "../../lib/errorText";
import { isTauriEnv } from "../../lib/tauriEnv";
import { useConsolesStore, type SavedConsole } from "../../state/consoles";
import { helperStoppedByHand } from "../../state/bringUp";
import { useConsoleSettings, useConsoleSettingsStore } from "../../state/consoleSettings";
import { recheckSoon, useConsoleRuntime } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";
import { ownIn, useOwnConsoles } from "../../state/ownConsoles";
import { AutoBringUpToggle, BringUpPlaylistSelect } from "./ConsoleBringUp";
import { Section } from "./SettingsLayout";

/** In place of the sections while no PS4 is saved. */
export function NoPs4() {
  const tr = useTr();
  const navigate = useNavigate();
  return (
    <Callout tone="info" title={tr("settings_ps4_none_title")}>
      <p>{tr("settings_ps4_none_body")}</p>
      <Button className="mt-2" size="sm" leftIcon={<Cable size={14} aria-hidden />} onClick={() => navigate("/connection")}>
        {tr("open_connection")}
      </Button>
    </Callout>
  );
}

const label = (c: SavedConsole) => (c.name && !c.name.includes(c.addr) ? `${c.name} (${c.addr})` : c.addr);

/** Which PS4 the tab is about: the one picked at the top. No picker of its own: two could name
 *  different consoles. */
export function Ps4Name({ console: c }: { console: SavedConsole }) {
  const tr = useTr();
  return (
    <>
      <h2 className="break-words text-base font-semibold" data-testid="settings-ps4-name">
        {label(c)}
      </h2>
      <p className="text-sm text-[var(--color-muted)]">{tr("settings_ps4_picker_hint_v2")}</p>
    </>
  );
}

/** Getting the helper onto it: by itself, and what goes with it. The app only (state/bringUp),
 *  but for what the PS4 does itself (nexHEN starting the helper). */
export function Connecting({ addr }: { addr: string }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(addr);
  const { reconnect, updateHelper } = useConsoleSettings(addr);
  const set = useConsoleSettingsStore((s) => s.set);
  const untested = (hint: string) => `${tr(hint)} ${tr("np_untested")}`;
  return (
    <div className="grid gap-3">
      {isTauriEnv() && (
        <>
          <AutoBringUpToggle addr={addr} hint={untested("auto_bringup_hint")} />
          <Toggle
            checked={reconnect}
            onChange={(on) => set(addr, { reconnect: on })}
            label={tr("auto_reconnect_label")}
            hint={untested("auto_reconnect_hint")}
            testId="auto-reconnect"
          />
          <Toggle
            checked={updateHelper}
            onChange={(on) => set(addr, { updateHelper: on })}
            label={tr("helper_auto_update_label")}
            hint={untested("helper_auto_update_hint")}
            testId="helper-auto-update"
          />
        </>
      )}
      <BringUpPlaylistSelect addr={addr} />
      <NexhenLine addr={addr} ready={light === "up"} />
    </div>
  );
}

export function RestMode({ addr }: { addr: string }) {
  const tr = useTr();
  const { restAfterJobs } = useConsoleSettings(addr);
  const set = useConsoleSettingsStore((s) => s.set);
  return (
    <div className="grid gap-3">
      <KeepPs4AwakeSettings addr={addr} />
      <Toggle
        checked={restAfterJobs}
        onChange={(on) => set(addr, { restAfterJobs: on })}
        label={tr("rest_after_label")}
        hint={tr("rest_after_hint")}
        testId="rest-after-jobs"
      />
    </div>
  );
}

/** Whether the person's set-up goes onto this PS4 for their other devices (state/ownConsoles). */
export function OwnPs4({ addr }: { addr: string }) {
  const tr = useTr();
  const own = useOwnConsoles((s) => ownIn(s.own, addr));
  const set = useOwnConsoles((s) => s.set);
  return (
    <Toggle
      checked={own}
      onChange={(on) => set(addr, on)}
      label={tr("own_ps4_label")}
      hint={tr("own_ps4_hint")}
      testId="own-ps4"
    />
  );
}

/** "Put this PS4 on Tailscale", as on its Connection card: its helper runs it. */
export function Ps4TailscaleSection({ addr }: { addr: string }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(addr);
  if (light === "up") return <Ps4Tailscale host={addr} />;
  return (
    <Section title={tr("tn_title_ps4")}>
      <p className="text-xs text-[var(--color-muted)]">{tr("err_helper_not_running")}</p>
    </Section>
  );
}

/** What is kept on the PS4 itself and set where it is used. The other screens are about the
 *  selected PS4: this one is selected first. */
export function OnOtherScreens({ addr }: { addr: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  const open = (to: string) => {
    if (useConsolesStore.getState().selected !== addr) useConsolesStore.getState().select(addr);
    navigate(to);
  };
  const links = [
    { to: "/console", key: "settings_ps4_fan_link" },
    { to: "/shared-folders", key: "settings_ps4_shares_link" },
    { to: "/connection", key: "settings_ps4_connection_link" },
  ];
  return (
    <>
      <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("settings_ps4_elsewhere_hint")}</p>
      <div className="flex flex-wrap gap-2">
        {links.map((l) => (
          <Button key={l.to} size="sm" rightIcon={<ArrowRight size={12} className="rtl:rotate-180" aria-hidden />} onClick={() => open(l.to)}>
            {tr(l.key)}
          </Button>
        ))}
      </div>
    </>
  );
}

/** For someone done with PS4Upload on this PS4: the helper deletes its own files there and stops. */
export function RemovePs4Upload({ console: c }: { console: SavedConsole }) {
  const tr = useTr();
  const { ask, dialog } = useConfirm();
  const { light } = useConsoleRuntime(c.addr);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  const remove = async () => {
    const r = await ask({
      title: tr("remove_ps4u_title", { name: c.name || tr("ps4_default_name") }),
      body: tr("remove_ps4u_body"),
      danger: true,
      confirmLabel: tr("remove_ps4u_go"),
      checkbox: { label: tr("remove_ps4u_drop_np"), initial: false },
    });
    if (!r.confirmed) return;
    logAction("remove PS4Upload from a PS4");
    setNote(null);
    setBusy(true);
    try {
      const res = await removeHelperFromPs4(c.addr, !r.checked);
      setNote(
        res.failed > 0
          ? { ok: false, text: tr("remove_ps4u_partly", { removed: res.removed, failed: res.failed }) }
          : { ok: true, text: tr("remove_ps4u_done", { removed: res.removed }) },
      );
      helperStoppedByHand(c.addr);
      recheckSoon(c.addr);
    } catch (e) {
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col items-start gap-3 text-sm" data-testid="settings-remove-ps4upload">
      {dialog}
      <p className="text-xs text-[var(--color-muted)]">{tr("remove_ps4u_body")}</p>
      <Button
        variant="danger"
        size="sm"
        leftIcon={<Trash2 size={14} aria-hidden />}
        loading={busy}
        disabled={light !== "up"}
        onClick={() => void remove()}
      >
        {tr("settings_remove_ps4u_button")}
      </Button>
      {light !== "up" && !note && <p className="text-xs text-[var(--color-muted)]">{tr("err_helper_not_running")}</p>}
      {note && (
        <p role={note.ok ? "status" : "alert"} className={`text-xs ${note.ok ? "text-[var(--color-muted)]" : "text-[var(--color-warn)]"}`}>
          {note.text}
        </p>
      )}
    </div>
  );
}
