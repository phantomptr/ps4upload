import { useCallback, useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, ChevronDown, ChevronRight, Circle, ExternalLink, Globe, Loader2, Settings2 } from "lucide-react";
import { useNavigate } from "react-router";
import { Button } from "../Button";
import { useConfirm } from "../ConfirmDialog";
import { useTr } from "../../state/lang";
import {
  allowList,
  bareHost,
  expiryDays,
  tailnetOp,
  tailnetStatus,
  tailnetVia,
  toggleAllowed,
  TailnetUnsupportedError,
  type TailnetConsoleOp,
  type TailnetEnable,
  type TailnetBlocked,
  type TailnetStatus,
} from "../../api/tailnet";
import { openLink } from "../../lib/webLink";
import { QrCode } from "../QrCode";
import { errorText } from "../../lib/errorText";
import { TailnetProblems } from "./TailnetProblems";
import { KeyExpiryHint, NameField, OnPausedSwitch, RenewButton } from "./TailnetBits";
import { DeviceRow, orderDevices, peerRows } from "./TailnetDevices";
import { ExtraPortsSection } from "./TailnetPorts";
import { ExtraEndpointsSection } from "./TailnetEndpoints";
import { useConsolesStore } from "../../state/consoles";
import { rosterRows } from "./TailnetDevices";
import { useTailnet, useTailnetStore } from "../../state/tailnet";

/** This PS4 added away, at its Tailscale address, and now met at home: one entry, the home one. */
function dropAwayEntry(host: string, ip: string): void {
  const { consoles, remove, select, selected } = useConsolesStore.getState();
  if (!ip || bareHost(host) === ip) return;
  const away = consoles.find((c) => bareHost(c.addr) === ip);
  if (!away) return;
  const wasSelected = selected === away.addr;
  remove(away.addr);
  if (wasSelected) select(host);
}

/** "Test it now" sends the PS4 through Tailscale from home for this long. */
const TEST_SECS = 120;

/**
 * "Put this PS4 on Tailscale": the console joins the user's tailnet through the helper and
 * serves only Remote Play and PS4Upload to it, and only to the devices on its list. Sign-in is
 * Tailscale's own page (a link and a QR code for the phone); the advanced fields are for a
 * Headscale server. A guided setup: this PS4 (1), each device you play from (2), then "Test it
 * now" (3), which sends this PS4 through Tailscale from home so you can see it work.
 */
export function Ps4Tailscale({ host, onStatus }: { host: string; /** Told what the PS4 says, each time it is read. */ onStatus?: (st: TailnetStatus) => void }) {
  const tr = useTr();
  const navigate = useNavigate();
  const { confirm, dialog } = useConfirm();
  const [st, setSt] = useState<TailnetStatus | null>(null);
  /** This device's own Tailscale (Settings › Tailscale): step 2. null until read. */
  const me = useTailnet();
  const [unsupported, setUnsupported] = useState(false);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [advanced, setAdvanced] = useState(false);
  const [controlUrl, setControlUrl] = useState("");
  const [deviceName, setDeviceName] = useState("");
  /** "Test it now": until when, and what it found. */
  const [testUntil, setTestUntil] = useState(0);
  const [testVia, setTestVia] = useState("");

  useEffect(() => {
    if (st) onStatus?.(st);
  }, [st, onStatus]);

  const refresh = useCallback(async () => {
    try {
      const next = await tailnetStatus(host);
      setSt(next);
      setUnsupported(false);
      dropAwayEntry(host, next.ip);
    } catch (e) {
      if (e instanceof TailnetUnsupportedError) setUnsupported(true);
    }
    await useTailnetStore.getState().read();
  }, [host]);

  useEffect(() => {
    void refresh();
    // While it is on, follow sign-in and paths; off, one read is enough.
    const t = window.setInterval(() => {
      if ((st?.enabled || testUntil) && !document.hidden) void refresh();
    }, 3000);
    return () => window.clearInterval(t);
  }, [refresh, st?.enabled, testUntil]);

  // While a test runs: how the engine reaches the PS4 now, and the end of the test.
  useEffect(() => {
    if (!testUntil) return;
    const t = window.setInterval(() => {
      if (Date.now() >= testUntil) {
        setTestUntil(0);
        setTestVia("");
        return;
      }
      void tailnetVia(host)
        .then((v) => setTestVia(v.via))
        .catch(() => undefined); // the next tick asks again
    }, 2000);
    return () => window.clearInterval(t);
  }, [testUntil, host]);

  const run = async (op: TailnetConsoleOp, opts: TailnetEnable = {}) => {
    setBusy(true);
    setErr("");
    try {
      setSt(await tailnetOp(host, op, opts));
    } catch (e) {
      if (e instanceof TailnetUnsupportedError) setUnsupported(true);
      else setErr(tr("tn_failed", { err: errorText(tr, e) }));
    } finally {
      setBusy(false);
    }
  };

  const signOut = async () => {
    const ok = await confirm({
      title: tr("tn_sign_out_title"),
      body: tr("tn_sign_out_warn_ps4"),
      confirmLabel: tr("tn_sign_out"),
      danger: true,
    });
    if (ok) await run("logout");
  };

  const testNow = async (on: boolean) => {
    setBusy(true);
    setErr("");
    try {
      await useTailnetStore.getState().run("test_path", { host, secs: on ? TEST_SECS : 0 });
      setTestUntil(on ? Date.now() + TEST_SECS * 1000 : 0);
      setTestVia("");
    } catch (e) {
      setErr(tr("tn_test_failed", { err: errorText(tr, e) }));
    } finally {
      setBusy(false);
    }
  };

  const state = st?.state ?? "off";
  const psOn = !!st?.enabled && state === "running" && !!st.ip;
  const selfOn = !!me && (me.backend === "builtin" ? me.state === "running" : me.backend === "system");
  const setUp = !!st && (st.enabled || !!st.signed_in);
  const days = st ? expiryDays(st.key_expiry) : null;
  const listed = allowList(st);
  // Step 3 stays done once "Try Tailscale now" reached this PS4 (the engine keeps it per console).
  const testedAt = me?.consoles?.find((c) => bareHost(c.host) === bareHost(host))?.tested_at ?? 0;
  return (
    <section
      className="flex flex-col gap-2 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface)] p-3"
      data-testid="tailnet-panel"
    >
      {dialog}
      <div className="flex items-center gap-2 text-sm font-semibold">
        <Globe size={16} />
        <span className="flex-1">{tr("tn_title_ps4")}</span>
        {setUp && !unsupported ? (
          <OnPausedSwitch
            on={!!st?.enabled}
            connecting={!!st?.enabled && state !== "running"}
            busy={busy}
            onChange={(on) => void run(on ? "enable" : "disable")}
            testId="tailnet-switch"
          />
        ) : null}
      </div>
      <p className="text-xs text-[var(--color-muted)]">
        {tr("tn_sub_setup")}
      </p>
      <ol className="flex flex-col gap-1 text-xs" data-testid="tailnet-steps">
        <Step done={psOn} n={1} text={tr("tn_step_ps4")} />
        <Step
          done={selfOn}
          n={2}
          text={tr("tn_step_devices")}
        />
        <Step
          done={(testVia !== "" && testVia !== "lan") || testedAt > 0}
          n={3}
          text={tr("tn_step_test")}
        />
      </ol>
      <p className="text-xs text-[var(--color-muted)]">
        {tr("tn_only_rp")}{" "}
        {tr("tn_no_wake")}
      </p>
      {unsupported ? (
        <p className="text-xs text-[var(--color-warn)]">
          {tr("tn_old_helper")}
        </p>
      ) : !setUp ? (
        <div className="flex flex-col gap-2">
          {state === "signed-out" && (
            <p className="text-xs">{tr("tn_signed_out")}</p>
          )}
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
                  placeholder={st?.hostname || tr("tn_default_name_ps4")}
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
              data-testid="tailnet-enable"
            >
              {busy ? <Loader2 size={14} className="animate-spin" /> : null}
              {tr("tn_enable")}
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          {!st?.enabled ? (
            <p className="text-xs text-[var(--color-muted)]" data-testid="tailnet-paused">
              {st?.pause_pending
                ? tr("tn_paused_ps4_pending")
                : tr("tn_paused_ps4")}
            </p>
          ) : state === "needs-login" && st.login_url ? (
            <div className="flex flex-col gap-2">
              <p className="text-xs">
                {tr("tn_sign_in")}
              </p>
              <div>
                <Button onClick={() => void openLink(st.login_url)} data-testid="tailnet-login">
                  <ExternalLink size={14} />
                  {tr("tn_open_link")}
                </Button>
              </div>
              <p className="text-xs text-[var(--color-muted)]">{tr("tn_scan")}</p>
              <QrCode text={st.login_url} label={st.login_url} size={160} testId="tailnet-login-qr" />
            </div>
          ) : state === "running" && st.ip ? (
            <div className="flex flex-col gap-1">
              <p className="text-xs" data-testid="tailnet-on-as">
                {tr("tn_on_as", { name: st.name.replace(/\.$/, ""), ip: st.ip })}
              </p>
              {selfOn ? (
                <p className="text-xs text-[var(--color-good)]" data-testid="tailnet-self-on">
                  {tr("tn_this_device_on")}
                </p>
              ) : (
                <div className="flex flex-wrap items-center gap-2">
                  <p className="text-xs" data-testid="tailnet-self-off">
                    {tr("tn_this_device_off")}
                  </p>
                  <Button size="sm" variant="secondary" leftIcon={<Settings2 size={14} />} onClick={() => navigate("/settings#tailscale")}>
                    {tr("tn_open_settings")}
                  </Button>
                </div>
              )}
              {selfOn ? (
                <div className="flex flex-wrap items-center gap-2" data-testid="tailnet-test">
                  {testUntil ? (
                    <>
                      <span className="text-xs">
                        {testVia && testVia !== "lan"
                          ? tr("tn_test_working")
                          : tr("tn_test_trying")}
                      </span>
                      <Button size="sm" variant="secondary" disabled={busy} onClick={() => void testNow(false)}>
                        {tr("tn_test_stop")}
                      </Button>
                    </>
                  ) : (
                    <Button size="sm" variant="secondary" disabled={busy} onClick={() => void testNow(true)} data-testid="tailnet-try-now">
                      {tr("tn_try_now")}
                    </Button>
                  )}
                </div>
              ) : null}
              <BlockedNotice
                blocked={st.blocked_recent ?? []}
                busy={busy}
                onAllow={(ip) => void run("allow_add", { ip })}
                onIgnore={(ip) => void run("blocked_ignore", { ip })}
              />
              <AllowSection st={st} busy={busy} listed={listed} onSave={(mode, list) => void run("allow", { allow_mode: mode, allow: list.join(",") })} />
              <ExtraPortsSection ports={st.extra_ports} busy={busy} onSave={(opts) => void run("ports", opts)} />
              <ExtraEndpointsSection
                endpoints={st.extra_endpoints}
                udpPort={st.udp_port}
                lanAddr={bareHost(host)}
                busy={busy}
                onSave={(opts) => void run("endpoints", opts)}
              />
            </div>
          ) : state === "wait-approval" ? (
            <p className="text-xs">
              {tr("tn_wait_approval")}
            </p>
          ) : (
            <p className="flex items-center gap-1 text-xs text-[var(--color-muted)]">
              <Loader2 size={12} className="animate-spin" />
              {tr("tn_connecting")}
            </p>
          )}
          <TailnetProblems st={st} testId="tailnet-problems" />
          {days !== null ? (
            <p className="text-xs text-[var(--color-warn)]" data-testid="tailnet-expiry">
              {tr("tn_key_expires", { days })}
            </p>
          ) : null}
          {st?.enabled && (days !== null || state === "running" || state === "signed-out") ? <KeyExpiryHint /> : null}
          <NameField
            current={st?.hostname ?? ""}
            placeholder={tr("tn_default_name_ps4")}
            busy={busy}
            onSave={(name) => void run("rename", { hostname: name })}
            testId="tailnet-name"
          />
          <div className="flex flex-wrap gap-2">
            {st?.enabled ? <RenewButton busy={busy} onRenew={() => void run("renew")} testId="tailnet-renew" /> : null}
            <Button size="sm" variant="ghost" onClick={() => void signOut()} disabled={busy} data-testid="tailnet-logout">
              {tr("tn_sign_out")}
            </Button>
          </div>
        </div>
      )}
      {err ? <p className="text-xs text-[var(--color-bad)]">{err}</p> : null}
    </section>
  );
}

/** "<device> tried to reach this PS4 over Tailscale: Allow / Ignore", for each device the PS4's
 *  list turned away lately (the helper's `blocked_recent`). Allow adds it to the list. */
export function BlockedNotice({
  blocked,
  busy,
  onAllow,
  onIgnore,
}: {
  blocked: TailnetBlocked[];
  busy: boolean;
  onAllow: (ip: string) => void;
  onIgnore: (ip: string) => void;
}) {
  const tr = useTr();
  if (blocked.length === 0) return null;
  return (
    <ul className="flex flex-col gap-1 text-xs" data-testid="tailnet-blocked">
      {blocked.map((b) => (
        <li
          key={b.ip}
          className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] border border-[var(--color-warn)] px-2 py-1"
        >
          <span className="min-w-0 flex-1 basis-[12rem]">
            {tr("tn_blocked_tried", { device: b.name.split(".")[0] || b.ip })}
          </span>
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => onAllow(b.ip)} data-testid="tailnet-blocked-allow">
            {tr("tn_blocked_allow")}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => onIgnore(b.ip)} data-testid="tailnet-blocked-ignore">
            {tr("tn_blocked_ignore")}
          </Button>
        </li>
      ))}
    </ul>
  );
}

function Step({ done, n, text }: { done: boolean; n: number; text: string }) {
  return (
    <li className="flex items-start gap-1.5">
      {done ? (
        <CheckCircle2 size={14} className="mt-px shrink-0 text-[var(--color-good)]" />
      ) : (
        <Circle size={14} className="mt-px shrink-0 text-[var(--color-muted)]" />
      )}
      <span>
        <span className="font-semibold">{n}.</span> {text}
      </span>
    </li>
  );
}

/** Who may reach this PS4 over Tailscale: the devices ticked here (the default: the ones added
 *  from PS4Upload), or every device on the Tailscale network (an opt-in, with a warning for a
 *  shared tailnet). Nothing from an older helper, which has no list. */
function AllowSection({
  st,
  busy,
  listed,
  onSave,
}: {
  st: TailnetStatus;
  busy: boolean;
  listed: string[];
  onSave: (mode: "listed" | "all", list: string[]) => void;
}) {
  const tr = useTr();
  const profiles = rosterRows(useConsolesStore((s) => s.consoles));
  if (!st.allow_mode) return null;
  const all = st.allow_mode === "all";
  const peers = st.peers.filter((p) => p.ip);
  // Listed devices that are not in the PS4's peer list now still show, by address.
  const extra = listed.filter((ip) => !peers.some((p) => p.ip === ip));
  return (
    <div className="mt-1 flex flex-col gap-1 border-t border-[var(--glass-edge)] pt-2 text-xs" data-testid="tailnet-allow">
      <span className="font-semibold">{tr("tn_allow_title")}</span>
      <label className="flex items-center gap-1.5">
        <input type="radio" checked={!all} disabled={busy} onChange={() => onSave("listed", listed)} />
        {tr("tn_allow_listed")}
      </label>
      <label className="flex items-center gap-1.5">
        <input type="radio" checked={all} disabled={busy} onChange={() => onSave("all", listed)} />
        {tr("tn_allow_all")}
      </label>
      {all ? (
        <p className="flex items-start gap-1 text-[var(--color-warn)]" data-testid="tailnet-allow-all-warn">
          <AlertTriangle size={12} className="mt-px shrink-0" />
          {tr("tn_allow_all_warn")}
        </p>
      ) : listed.length === 0 ? (
        <p className="text-[var(--color-warn)]" data-testid="tailnet-allow-empty">
          {tr("tn_allow_empty")}
        </p>
      ) : null}
      {all ? null : (
        <ul className="flex flex-col gap-0.5" data-testid="tailnet-allow-list">
          {orderDevices(peerRows(peers), { profiles }).map((d) => (
            <DeviceRow
              key={d.ip}
              d={d}
              lead={
                <input
                  type="checkbox"
                  aria-label={d.name.split(".")[0] || d.ip}
                  checked={listed.includes(d.ip)}
                  disabled={busy}
                  onChange={(e) => onSave("listed", toggleAllowed(listed, d.ip, e.target.checked))}
                />
              }
            />
          ))}
          {extra.map((ip) => (
            <li key={ip}>
              <label className="flex items-center gap-1.5">
                <input type="checkbox" checked disabled={busy} onChange={() => onSave("listed", toggleAllowed(listed, ip, false))} />
                <span className="text-[var(--color-muted)]">{ip}</span>
              </label>
            </li>
          ))}
          {peers.length === 0 && extra.length === 0 ? (
            <li className="text-[var(--color-muted)]">{tr("tn_no_peers")}</li>
          ) : null}
        </ul>
      )}
      <p className="text-[var(--color-muted)]">
        {tr("tn_allow_auto")}
      </p>
    </div>
  );
}
