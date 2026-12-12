import { useEffect, useState } from "react";
import { Globe, House } from "lucide-react";
import { deviceTailscale, tailnetCheck, type PathCheck as Check, type TailnetCheck } from "../api/tailnet";
import { useTr, type Translator } from "../state/lang";

/** What each port is, in words. */
function portName(tr: Translator, port: number): string {
  switch (port) {
    case 9021:
      return tr("pc_port_loader");
    case 9130:
      return tr("pc_port_helper");
    case 9295:
      return tr("pc_port_rp");
    default:
      return String(port);
  }
}

/** One line for this device's Tailscale. */
export function deviceLine(tr: Translator, c: TailnetCheck | null): string {
  switch (deviceTailscale(c?.device)) {
    case "builtin-on":
      return tr("pc_device_builtin_on");
    case "builtin-connecting":
      return tr("pc_device_builtin_connecting");
    case "builtin-paused":
      return tr("pc_device_builtin_paused");
    case "system":
      return tr("pc_device_system");
    case "signed-out":
    case "none":
      return tr("pc_device_none");
  }
}

/** Why Tailscale was not tried when the home network did not answer, or null. */
export function notTriedLine(tr: Translator, c: TailnetCheck): string | null {
  if (c.tailnet || c.used !== "none") return null;
  if (c.tailnet_ip) return tr("pc_tailnet_not_tried");
  if (c.tailnet_not_tried === "no_address") return tr("pc_tailnet_no_address");
  return null;
}

export function Lines({ checks, tr }: { checks: Check[]; tr: Translator }) {
  return (
    <ul className="ms-5 flex flex-col gap-0.5">
      {checks.map((c) => (
        <li key={c.port} className="flex justify-between gap-2">
          <span>{portName(tr, c.port)}</span>
          <span className={c.open ? "text-[var(--color-good)]" : "text-[var(--color-muted)]"}>
            {c.open ? tr("pc_answered") : tr("pc_no_answer")}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** The check's answer, drawn (render-tested on its own). */
export function PathCheckView({ c }: { c: TailnetCheck }) {
  const tr = useTr();
  const notTried = notTriedLine(tr, c);
  const via =
    c.tailnet?.backend === "system"
      ? tr("pc_via_system", { ip: c.tailnet.ip })
      : c.tailnet
        ? tr("pc_via_builtin", { ip: c.tailnet.ip })
        : "";
  return (
    <div className="mt-1 flex flex-col gap-1 text-xs" data-testid="path-check">
      <div className="flex items-center gap-1 font-medium">
        <House size={12} aria-hidden />
        {tr("pc_home")}
      </div>
      <Lines checks={c.home} tr={tr} />
      {c.tailnet ? (
        <>
          <div className="mt-1 flex items-center gap-1 font-medium" data-testid="path-check-tailnet">
            <Globe size={12} aria-hidden />
            {via}
          </div>
          <Lines checks={c.tailnet.checks} tr={tr} />
          {c.used !== "none" ? <p className="text-[var(--color-good)]">{tr("pc_used_tailnet")}</p> : null}
        </>
      ) : notTried ? (
        <p className="text-[var(--color-muted)]" data-testid="path-check-not-tried">
          {notTried}
        </p>
      ) : null}
      <p className="text-[var(--color-muted)]" data-testid="path-check-device">
        {deviceLine(tr, c)}
      </p>
    </div>
  );
}

/**
 * The Connection check by path: what answered on the home network, and, when nothing did and
 * this PS4 is on Tailscale, what answered over Tailscale. Plus this device's own Tailscale state.
 * Runs once per check (`nonce`); nothing in the background.
 */
export function PathCheck({ host, nonce }: { host: string; nonce: number }) {
  const [c, setC] = useState<TailnetCheck | null>(null);
  useEffect(() => {
    if (!nonce || !host) return;
    let live = true;
    setC(null);
    void tailnetCheck(host).then((r) => {
      if (live) setC(r);
    });
    return () => {
      live = false;
    };
  }, [host, nonce]);
  return c ? <PathCheckView c={c} /> : null;
}
