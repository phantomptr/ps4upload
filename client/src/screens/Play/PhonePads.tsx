// Play › Use a phone as a controller: the QR code a phone's camera opens (or a link, over the
// internet), the phones playing or watching, and the ones asking. The engine's side is
// pad_link.rs; the phone's page is /pad.
import { useCallback, useEffect, useRef, useState } from "react";
import { Check, Copy, RefreshCw, Smartphone, X } from "lucide-react";
import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { QrCode } from "../../components/QrCode";
import { SegmentedControl } from "../../components/SegmentedControl";
import { safeGetItem, safeSetItem } from "../../lib/safeStorage";
import { useTr } from "../../state/lang";
import { allowTap, askText, decidePad, kickPad, openPadLink, padControl, padInternet, phoneName, watchUrl, type PadLinkState } from "./padLink";

/** The network the link was last for, on this device. */
const NETWORK_KEY = "ps4upload.rp.phone_network.v1";
type Network = "home" | "internet";

/** Why there is no internet link, in words; null when there is nothing to say. */
function netNote(tr: ReturnType<typeof useTr>, why: string | null, net: PadLinkState["internet"]): { text: string; warn: boolean } | null {
  if (why === "internet_off") return { warn: true, text: tr("pt_wifi_only_setting") };
  if (why === "hub_url") return { warn: true, text: tr("pt_net_hub_url") };
  if (why) return { warn: true, text: `${tr("pt_net_link_failed")} (${why})` };
  if (!net) return null;
  if ((net.hubState === "error" || net.hubState === "reconnecting") && net.hubError) return { warn: true, text: `${tr("pt_net_hub_down")} (${net.hubError})` };
  return net.hubState === "connecting" ? { warn: false, text: tr("pt_net_hub_connecting") } : null;
}

/** Allow and No for a phone that asked. One over the internet would play with the host's own
 *  profile, so its Allow takes a second press. */
export function PadAskButtons({ p }: { p: PadLinkState["pending"][number] }) {
  const tr = useTr();
  const [armed, setArmed] = useState(false);
  return (
    <>
      <Button
        size="sm"
        variant={armed ? "danger" : "primary"}
        onClick={() => (allowTap(p, armed) === "arm" ? setArmed(true) : void decidePad(p.id, true))}
        data-testid="pad-ask-allow"
      >
        {armed ? tr("rp_phone_allow_as_me") : tr("rp_phone_allow")}
      </Button>
      <Button size="sm" variant="ghost" onClick={() => void decidePad(p.id, false)} data-testid="pad-ask-deny">
        {tr("rp_phone_deny")}
      </Button>
    </>
  );
}

export function PhonePads({
  addr,
  link,
  onLink,
  onClose,
}: {
  addr: string;
  link: PadLinkState;
  onLink: (s: PadLinkState) => void;
  onClose: () => void;
}) {
  const tr = useTr();
  const [failed, setFailed] = useState(false);
  const [mode, setMode] = useState<"play" | "watch">("play");
  const [network, setNetworkState] = useState<Network>(() => (safeGetItem(NETWORK_KEY) === "internet" ? "internet" : "home"));
  const [picked, setPicked] = useState<string | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const asking = useRef(false);

  useEffect(() => {
    let alive = true;
    void openPadLink(true, addr).then((s) => {
      if (!alive) return;
      setFailed(!s);
      if (s) onLink(s);
    });
    return () => {
      alive = false;
    };
  }, [addr, onLink]);

  const askNet = useCallback(
    async (renew: boolean) => {
      if (asking.current) return;
      asking.current = true;
      try {
        const r = await padInternet(addr, renew);
        setWhy(r.error);
        if (r.state) onLink(r.state);
      } finally {
        asking.current = false;
      }
    },
    [addr, onLink],
  );
  const onInternet = network === "internet";
  const needNet = onInternet && link.open && !link.internet && !why && !failed;
  useEffect(() => {
    if (needNet) void askNet(false);
  }, [needNet, askNet]);

  const setNetwork = (n: Network) => {
    setNetworkState(n);
    safeSetItem(NETWORK_KEY, n);
    setWhy(null);
  };
  const urls = link.urls.length ? link.urls : link.url ? [link.url] : [];
  const home = picked && urls.includes(picked) ? picked : (urls[0] ?? null);
  const base = onInternet ? (link.internet?.url ?? null) : home;
  const shown = base && mode === "watch" ? watchUrl(base) : base;
  const note = onInternet ? netNote(tr, why, link.internet) : null;
  const connecting = link.netPeers.some((p) => p.path === "connecting");
  const lost = link.netPeers.some((p) => p.path === "failed");

  const copy = async () => {
    if (!shown) return;
    try {
      await navigator.clipboard.writeText(shown);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // No clipboard here: the link is on screen to copy by hand.
    }
  };

  return (
    <Card
      title={tr("rp_phone_title")}
      icon={Smartphone}
      actions={
        <button type="button" onClick={onClose} aria-label={tr("rp_phone_close")} title={tr("rp_phone_close")} className="rounded-full p-2 hover:bg-[var(--color-surface-3)]">
          <X size={16} aria-hidden />
        </button>
      }
    >
      <div className="flex flex-col gap-3" data-testid="phone-pads">
        <div className="flex flex-wrap gap-2">
          <SegmentedControl
            ariaLabel={tr("rp_phone_title")}
            value={mode}
            onChange={(v) => setMode(v as "play" | "watch")}
            segments={[
              { value: "play", label: tr("rp_phone_mode_play") },
              { value: "watch", label: tr("rp_phone_mode_watch") },
            ]}
          />
          <SegmentedControl
            ariaLabel={tr("net_internet")}
            value={network}
            onChange={(v) => setNetwork(v as Network)}
            segments={[
              { value: "home", label: tr("net_home") },
              { value: "internet", label: tr("net_internet") },
            ]}
          />
        </div>
        {failed || (!onInternet && link.open && !shown) ? (
          <p className="text-sm text-[var(--color-warn)]" data-testid="phone-pads-no-address">
            {tr("rp_phone_no_address")}
          </p>
        ) : (
          <div className="flex flex-wrap items-start gap-4">
            {shown && <QrCode text={shown} label={tr("rp_phone_qr")} testId="phone-pads-qr" />}
            <div className="min-w-0 flex-1 basis-56 space-y-2 text-sm">
              <p>{tr(mode === "play" ? "rp_phone_how" : onInternet ? "rp_watch_net_how" : "rp_watch_how")}</p>
              {mode === "watch" && <p className="text-xs text-[var(--color-muted)]">{tr("rp_watch_cost")}</p>}
              {shown && (
                <p className="break-all font-mono text-xs text-[var(--color-muted)]" dir="ltr" data-testid="phone-pads-url">
                  {shown}
                </p>
              )}
              <div className="flex flex-wrap gap-2">
                {shown && (
                  <Button size="sm" variant="secondary" leftIcon={copied ? <Check size={14} aria-hidden /> : <Copy size={14} aria-hidden />} onClick={() => void copy()}>
                    {copied ? tr("pt_copied") : tr("pt_copy")}
                  </Button>
                )}
                {onInternet && (shown || why) && (
                  <Button size="sm" variant="ghost" leftIcon={<RefreshCw size={14} aria-hidden />} onClick={() => void askNet(!!shown)}>
                    {shown ? tr("pt_new_link") : tr("join_retry")}
                  </Button>
                )}
              </div>
              {note && <p className={`text-xs ${note.warn ? "text-[var(--color-warn)]" : "text-[var(--color-muted)]"}`}>{note.text}</p>}
              {!onInternet && urls.length > 1 && (
                <label className="flex flex-col gap-1 text-xs text-[var(--color-muted)]">
                  {tr("rp_phone_other_network")}
                  <select
                    className="min-h-9 max-w-xs rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm"
                    value={home ?? ""}
                    onChange={(e) => setPicked(e.target.value)}
                    dir="ltr"
                  >
                    {urls.map((u) => (
                      <option key={u} value={u}>
                        {hostOf(u)}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {!onInternet && <p className="text-xs text-[var(--color-muted)]">{tr("rp_phone_android_lan")}</p>}
              <p className="text-xs text-[var(--color-muted)]">{tr("ps4_room_not_tried")}</p>
            </div>
          </div>
        )}
        {link.pending.length > 0 && (
          <ul className="space-y-2" data-testid="phone-pads-pending">
            {link.pending.map((p) => (
              <li key={p.id} className="flex flex-wrap items-center gap-2 text-sm">
                <span className="min-w-0 flex-1">{askText(tr, p)}</span>
                <PadAskButtons p={p} />
              </li>
            ))}
          </ul>
        )}
        {connecting && (
          <p className="text-xs text-[var(--color-muted)]">
            {tr("rp_phone_net_phone")} · {tr("pt_net_connecting")}
          </p>
        )}
        {lost && (
          <p className="text-xs text-[var(--color-warn)]">
            {tr("rp_phone_net_phone")} · {tr("pt_net_peer_failed")}
          </p>
        )}
        {link.pads.length > 0 && (
          <ul className="space-y-2" data-testid="phone-pads-list">
            {link.pads.map((p) => (
              <li key={p.id} className="flex flex-wrap items-center gap-2 text-sm">
                <span className="h-2 w-2 rounded-full bg-[var(--color-good)]" aria-hidden />
                <span className="min-w-0 flex-1 truncate">
                  {[
                    phoneName(tr, p.name),
                    p.watch ? tr(p.control ? "rp_watch_has_control" : "rp_watch_watching") : "",
                    p.via === "internet" ? tr("net_internet") : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
                {/* Over the internet a watcher only watches. */}
                {p.watch && p.via !== "internet" && (
                  <Button size="sm" variant="ghost" onClick={() => void padControl(p.id, !p.control)}>
                    {tr(p.control ? "rp_watch_take_back" : "rp_watch_give")}
                  </Button>
                )}
                <Button size="sm" variant="ghost" onClick={() => void kickPad(p.id)} data-testid="phone-pads-kick">
                  {tr("rp_phone_kick")}
                </Button>
              </li>
            ))}
          </ul>
        )}
        {link.open && (
          <div>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => {
                void openPadLink(false, addr).then((s) => s && onLink(s));
                onClose();
              }}
              data-testid="phone-pads-stop"
            >
              {tr("rp_phone_stop")}
            </Button>
          </div>
        )}
      </div>
    </Card>
  );
}

/** A link's address alone ("192.168.1.5:19310"). */
function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
