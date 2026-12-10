import { useEffect, useRef, useState } from "react";
import { fetchNetCheck } from "../../lib/room/myNet";
import type { NetCheck } from "../../lib/room/netWhy";
import { checkLines, netTierLabel } from "../../lib/room/netWhyText";
import { invitesBody, joinApi, portOk, type NetSettings, type NetSettingsBody } from "../../screens/Play/playTogetherState";
import { getEngineUrl } from "../../state/engine";
import { useTr } from "../../state/lang";
import { useSelectedAddr } from "../../state/selectedConsole";
import { Button } from "../Button";
import { Card } from "../Card";
import { SegmentedControl } from "../SegmentedControl";
import { Toggle } from "../Toggle";

/**
 * Settings › Play Room: where invites work, the router's port, the connection check and whether
 * PS4Upload Play finds this computer. The engine keeps one set for every PS4.
 */
export function PlayRoomSettings() {
  const tr = useTr();
  // Any console's address reads and writes them; the engine only needs one to answer about.
  const addr = useSelectedAddr() ?? "";
  const [net, setNet] = useState<NetSettings | null>(null);
  const [unread, setUnread] = useState(false);
  const [port, setPort] = useState("");
  const [portSaved, setPortSaved] = useState(false);
  const [portRefused, setPortRefused] = useState(false);
  // What the port box was last filled with: one being typed in is left alone.
  const filled = useRef("");

  useEffect(() => {
    let alive = true;
    void joinApi.read(addr).then((s) => {
      if (!alive) return;
      setUnread(!s);
      if (!s) return;
      setNet(s.settings);
      const now = s.settings.port ? String(s.settings.port) : "";
      const was = filled.current;
      filled.current = now;
      setPort((cur) => (cur === was ? now : cur));
    });
    return () => {
      alive = false;
    };
  }, [addr]);

  const save = async (body: NetSettingsBody, shown?: NetSettings): Promise<boolean> => {
    const before = net;
    if (shown) setNet(shown);
    const r = await joinApi.netSettings(addr, body);
    if (r.state) setNet(r.state.settings);
    // Refused or not reached: the switch goes back to what is saved.
    else if (shown) setNet((cur) => (cur === shown ? before : cur));
    return !!r.state;
  };

  const num = Number(port);
  const portBad = port !== "" && !portOk(num);
  return (
    <Card title={tr("room_title")}>
      {!net || net.internetInvites === null ? (
        <p className="text-sm text-[var(--color-muted)]">{unread ? tr("room_err_engine") : tr("checking")}</p>
      ) : (
        <div className="flex flex-col gap-4" data-testid="play-room-settings">
          <div className="flex flex-col items-start gap-1.5">
            <p className="text-sm font-medium">{tr("pt_set_invites")}</p>
            <SegmentedControl
              ariaLabel={tr("pt_set_invites")}
              value={net.invites ?? "anywhere"}
              onChange={(v) => {
                const invites = v === "wifi" ? "wifi" : "anywhere";
                void save(invitesBody(invites), { ...net, invites, internetInvites: invites === "anywhere" });
              }}
              segments={[
                { value: "anywhere", label: tr("pt_set_invites_anywhere") },
                { value: "wifi", label: tr("pt_set_invites_wifi") },
              ]}
            />
            <p className="text-xs text-[var(--color-muted)]">{tr(net.invites === "wifi" ? "pt_set_invites_wifi_hint" : "pt_set_invites_anywhere_hint")}</p>
          </div>
          <Toggle checked={net.upnp} onChange={(on) => void save({ upnp: on }, { ...net, upnp: on })} label={tr("pt_set_upnp")} hint={tr("pt_set_upnp_hint")} />
          {net.port !== null && (
            <form
              className="flex flex-col gap-1 text-sm"
              onSubmit={(e) => {
                e.preventDefault();
                if (portBad || port === "") return;
                void save({ port: num }).then((ok) => {
                  setPortSaved(ok);
                  setPortRefused(!ok);
                });
              }}
            >
              <label htmlFor="play-room-port" className="font-medium">
                {tr("pt_set_port")}
              </label>
              <div className="flex items-center gap-2">
                <input
                  id="play-room-port"
                  className="min-h-10 w-28 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 font-mono text-sm"
                  inputMode="numeric"
                  dir="ltr"
                  value={port}
                  aria-invalid={portBad || undefined}
                  onChange={(e) => {
                    setPort(e.target.value.replace(/[^0-9]/g, "").slice(0, 5));
                    setPortSaved(false);
                    setPortRefused(false);
                  }}
                  data-testid="play-room-port"
                />
                <Button type="submit" size="sm" variant="secondary" disabled={portBad || port === "" || num === net.port}>
                  {tr("save")}
                </Button>
              </div>
              {portBad || portRefused ? (
                <p role="alert" className="text-xs text-[var(--color-bad)]">
                  {tr("pt_set_port_bad")}
                </p>
              ) : (
                <p className="text-xs text-[var(--color-muted)]">{tr(portSaved ? "pt_set_port_saved" : "pt_set_port_hint")}</p>
              )}
            </form>
          )}
          {net.invites !== "wifi" && <ConnectionCheck port={net.port || null} />}
          <Toggle
            checked={net.videoTrack}
            onChange={(on) => void save({ video_track: on }, { ...net, videoTrack: on })}
            label={tr("pt_set_video_track")}
            hint={tr("pt_set_video_track_hint")}
          />
          <Toggle
            checked={net.playDiscovery}
            onChange={(on) => void save({ play_discovery: on }, { ...net, playDiscovery: on })}
            label={tr("pt_set_play_discovery")}
            hint={tr("pt_set_play_discovery_hint")}
          />
        </div>
      )}
    </Card>
  );
}

/** How easily friends on other networks reach this computer: the last check (one runs by itself
 *  when a room opens), and a new one on the button. Nothing is changed on the router. */
function ConnectionCheck({ port }: { port: number | null }) {
  const tr = useTr();
  const [check, setCheck] = useState<NetCheck | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let alive = true;
    void fetchNetCheck(getEngineUrl(), false).then((c) => {
      if (alive && c) setCheck(c);
    });
    return () => {
      alive = false;
    };
  }, []);
  const run = async () => {
    setBusy(true);
    setFailed(false);
    const c = await fetchNetCheck(getEngineUrl(), true);
    setBusy(false);
    if (c) setCheck(c);
    else setFailed(true);
  };
  const lines = check ? checkLines(tr, check, port) : null;
  const tone = check?.tier === "open" ? "text-[var(--color-good)]" : check?.tier === "strict" ? "text-[var(--color-warn)]" : "";
  return (
    <div className="flex flex-col gap-1.5" data-testid="connection-check">
      <div className="flex flex-wrap items-center gap-2">
        <p className="text-sm font-medium">{tr("pt_check_title")}</p>
        {check && <span className={`text-sm font-semibold ${tone}`}>{netTierLabel(tr, check.tier)}</span>}
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => void run()} data-testid="connection-check-run">
          {busy ? tr("pt_check_running") : tr("pt_check_run")}
        </Button>
      </div>
      {lines ? (
        <>
          <p className="text-xs">{lines.body}</p>
          <ul className="flex flex-col gap-0.5 text-xs">
            {lines.notes.map((n) => (
              <li key={n.id} className={n.warn ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]"}>
                {n.text}
              </li>
            ))}
          </ul>
        </>
      ) : (
        <p className="text-xs text-[var(--color-muted)]">{tr("pt_check_hint")}</p>
      )}
      {failed && <p className="text-xs text-[var(--color-warn)]">{tr("pt_check_failed")}</p>}
    </div>
  );
}
