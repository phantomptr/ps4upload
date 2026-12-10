import { useCallback, useEffect, useRef, useState } from "react";
import { Cable, ChevronDown, ChevronRight, ExternalLink, Loader2 } from "lucide-react";
import { useLocation, useNavigate } from "react-router";
import { Button } from "../Button";
import { useConfirm } from "../ConfirmDialog";
import { useTr } from "../../state/lang";
import { useConsolesStore } from "../../state/consoles";
import { useTailnet, useTailnetStore } from "../../state/tailnet";
import { DEVICES_READ_MS, DeviceList, orderDevices, peerRows, rosterRows } from "./TailnetDevices";
import {
  expiryDays,
  shouldAskSystemChoice,
  type AppTailnetOp,
  type AppTailnetOpts,
} from "../../api/tailnet";
import { openLink } from "../../lib/webLink";
import { QrCode } from "../QrCode";
import { errorText } from "../../lib/errorText";
import { TailnetProblems } from "./TailnetProblems";
import { addOnTailscale } from "./FoundOnTailscale";
import { NameField, OnPausedSwitch, RenewButton } from "./TailnetBits";

/**
 * Settings › Tailscale: this device on Tailscale. Either PS4Upload's own node, built into the app
 * (no Tailscale app, no VPN), or, when the official Tailscale app already runs here, that app.
 * Either way the app reaches a console that is on Tailscale ("Put this PS4 on Tailscale" on the
 * Connection screen) only when its home address does not answer.
 */
export function TailscaleSettings() {
  const tr = useTr();
  const navigate = useNavigate();
  const { hash } = useLocation();
  const { confirm, dialog } = useConfirm();
  const root = useRef<HTMLDivElement>(null);
  const st = useTailnet();
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [advanced, setAdvanced] = useState(false);
  const [controlUrl, setControlUrl] = useState("");
  const [deviceName, setDeviceName] = useState("");

  const refresh = useCallback(() => useTailnetStore.getState().read(), []);

  // Every few seconds while the screen is visible (sign-in, connecting and the device list move on
  // their own), and at once when it comes back to the front. Nothing while hidden.
  useEffect(() => {
    void refresh();
    const t = window.setInterval(() => {
      if (!document.hidden) void refresh();
    }, DEVICES_READ_MS);
    const now = () => {
      if (!document.hidden) void refresh();
    };
    window.addEventListener("focus", now);
    document.addEventListener("visibilitychange", now);
    return () => {
      window.clearInterval(t);
      window.removeEventListener("focus", now);
      document.removeEventListener("visibilitychange", now);
    };
  }, [refresh]);

  const profiles = rosterRows(useConsolesStore((s) => s.consoles));
  const [refreshing, setRefreshing] = useState(false);
  const refreshNow = async () => {
    setRefreshing(true);
    try {
      await refresh();
    } finally {
      setRefreshing(false);
    }
  };
  const run = async (op: AppTailnetOp, opts: AppTailnetOpts = {}) => {
    setBusy(true);
    setErr("");
    try {
      await useTailnetStore.getState().run(op, opts);
    } catch (e) {
      setErr(tr("tn_app_failed", { err: errorText(tr, e) }));
    } finally {
      setBusy(false);
    }
  };

  const signOut = async () => {
    const ok = await confirm({
      title: tr("tn_app_sign_out_title"),
      body: tr("tn_app_sign_out_warn"),
      confirmLabel: tr("tn_sign_out"),
      danger: true,
    });
    if (ok) await run("logout");
  };

  // The Connection screen's "Open Settings › Tailscale" lands here.
  useEffect(() => {
    if (hash === "#tailscale") root.current?.scrollIntoView({ block: "start", behavior: "smooth" });
  }, [hash]);

  const state = st?.state ?? "off";
  const days = st ? expiryDays(st.key_expiry) : null;
  const setUp = !!st && (st.enabled || !!st.signed_in);
  const usingSystem = !!st && !setUp && st.backend === "system";
  const defaultName = st?.default_hostname ?? "";
  return (
    <div ref={root} id="tailscale" className="flex flex-col gap-2 scroll-mt-4" data-testid="tailscale-settings">
      {dialog}
      <p className="text-xs text-[var(--color-muted)]">
        {tr("tn_app_sub")}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <p className="text-xs text-[var(--color-muted)]" data-testid="tailscale-ps4-step">
          {tr("tn_app_ps4_step", { panel: tr("tn_title_ps4") })}
        </p>
        <Button size="sm" variant="ghost" leftIcon={<Cable size={14} />} onClick={() => navigate("/connection")}>
          {tr("tn_open_connection")}
        </Button>
      </div>
      {shouldAskSystemChoice(st) ? (
        <div
          className="flex flex-col gap-2 rounded-[var(--radius-card)] border border-[var(--glass-edge)] p-2"
          data-testid="tailscale-system-ask"
        >
          <p className="text-xs">
            {tr("tn_system_ask")}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={busy} onClick={() => void run("system_choice", { choice: "system" })} data-testid="tailscale-use-system">
              {tr("tn_system_use")}
            </Button>
            <Button size="sm" variant="secondary" disabled={busy} onClick={() => void run("system_choice", { choice: "own" })}>
              {tr("tn_system_own")}
            </Button>
          </div>
        </div>
      ) : usingSystem ? (
        <div className="flex flex-col gap-1" data-testid="tailscale-system-in-use">
          <p className="text-xs">
            {st?.system?.ip
              ? tr("tn_system_in_use_ip", { ip: st.system.ip })
              : tr("tn_system_in_use")}
          </p>
          <p className="text-xs text-[var(--color-muted)]">
            {tr("tn_system_in_use_note")}
          </p>
          <div>
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run("system_choice", { choice: "own" })}>
              {tr("tn_system_switch_own")}
            </Button>
          </div>
        </div>
      ) : null}
      {usingSystem || shouldAskSystemChoice(st) ? null : !setUp ? (
        <div className="flex flex-col gap-2">
          <button
            type="button"
            className="flex items-center gap-1 text-start text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]"
            onClick={() => setAdvanced((v) => !v)}
          >
            {advanced ? <ChevronDown size={12} /> : <ChevronRight size={12} className="rtl:rotate-180" />}
            {tr("tn_advanced")}
          </button>
          {advanced && (
            <div className="flex flex-col gap-2">
              <label className="flex flex-col gap-1 text-xs">
                {tr("tn_device_name")}
                <input
                  className="rounded border border-[var(--glass-edge)] bg-transparent px-2 py-1"
                  value={deviceName}
                  maxLength={63}
                  placeholder={st?.hostname || defaultName}
                  onChange={(e) => setDeviceName(e.target.value)}
                />
              </label>
              <label className="flex flex-col gap-1 text-xs">
                {tr("tn_control_url")}
                <input
                  className="rounded border border-[var(--glass-edge)] bg-transparent px-2 py-1"
                  value={controlUrl}
                  placeholder={st?.control_url || "https://controlplane.tailscale.com"}
                  onChange={(e) => setControlUrl(e.target.value)}
                  spellCheck={false}
                />
              </label>
            </div>
          )}
          <div>
            <Button
              onClick={() => void run("enable", { control_url: controlUrl.trim(), hostname: deviceName.trim() })}
              disabled={busy}
              data-testid="app-tailnet-enable"
            >
              {busy ? <Loader2 size={14} className="animate-spin" /> : null}
              {tr("tn_app_enable")}
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <div className="flex items-center gap-2 text-xs">
            <span className="flex-1">{tr("tn_state_self")}</span>
            <OnPausedSwitch
              on={!!st?.enabled}
              connecting={!!st?.enabled && state !== "running"}
              busy={busy}
              onChange={(on) => void run(on ? "enable" : "disable")}
              testId="app-tailnet-switch"
            />
          </div>
          {!st?.enabled ? (
            <p className="text-xs text-[var(--color-muted)]" data-testid="app-tailnet-paused">
              {tr("tn_app_paused")}
            </p>
          ) : state === "needs-login" && st.login_url ? (
            <div className="flex flex-col gap-2">
              <p className="text-xs">
                {tr("tn_app_sign_in")}
              </p>
              <div>
                <Button onClick={() => void openLink(st.login_url)} data-testid="app-tailnet-login">
                  <ExternalLink size={14} />
                  {tr("tn_open_link")}
                </Button>
              </div>
              <p className="text-xs text-[var(--color-muted)]">{tr("tn_scan")}</p>
              <QrCode text={st.login_url} label={st.login_url} size={160} testId="app-tailnet-login-qr" />
            </div>
          ) : state === "running" && st.ip ? (
            <div className="flex flex-col gap-1">
              <p className="text-xs" data-testid="app-tailnet-on-as">
                {tr("tn_app_on_as", { name: st.name.replace(/\.$/, ""), ip: st.ip })}
              </p>
              {st.renamed_to ? (
                <p className="text-xs text-[var(--color-muted)]" data-testid="app-tailnet-renamed">
                  {tr("tn_renamed_by_tailscale", { name: st.renamed_to })}
                </p>
              ) : null}
              <p className="text-xs text-[var(--color-muted)]">
                {tr("tn_app_away_note")}
              </p>
              <DeviceList
                devices={orderDevices(peerRows(st.peers), {
                  self: st.ip ? { name: st.name, ip: st.ip } : null,
                  consoles: st.consoles ?? [],
                  profiles,
                })}
                refreshing={refreshing}
                onRefresh={() => void refreshNow()}
                onAdd={(d) => void addOnTailscale(d.ip, null, d.name)}
              />
            </div>
          ) : state === "wait-approval" ? (
            <p className="text-xs">
              {tr("tn_app_wait_approval")}
            </p>
          ) : (
            <p className="flex items-center gap-1 text-xs text-[var(--color-muted)]">
              <Loader2 size={12} className="animate-spin" />
              {tr("tn_connecting")}
            </p>
          )}
          <TailnetProblems st={st} testId="app-tailnet-problems" />
          {days !== null ? (
            <p className="text-xs text-[var(--color-warn)]">
              {tr("tn_app_key_expires", { days })}
            </p>
          ) : null}
          <NameField
            current={st?.hostname ?? ""}
            placeholder={defaultName}
            busy={busy}
            onSave={(name) => void run("rename", { hostname: name })}
            testId="app-tailnet-name"
          />
          <div className="flex flex-wrap gap-2">
            {st?.enabled ? <RenewButton busy={busy} onRenew={() => void run("renew")} testId="app-tailnet-renew" /> : null}
            <Button size="sm" variant="ghost" onClick={() => void signOut()} disabled={busy} data-testid="app-tailnet-logout">
              {tr("tn_sign_out")}
            </Button>
          </div>
        </div>
      )}
      {err ? <p className="text-xs text-[var(--color-bad)]">{err}</p> : null}
    </div>
  );
}
