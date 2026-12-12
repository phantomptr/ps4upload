// "Invite a device": a QR code and link that add this PS4 to another device's PS4Upload. The link
// carries only how to reach the PS4 (its home and Tailscale addresses); nothing in it lets anyone
// in. The PS4 lets the new device in the way it always does: with "Ask before a new device can
// connect" on, the device asks, and this sheet (or any device that uses the PS4) answers.

import { useEffect, useState } from "react";
import { Check, Copy, Loader2, ShieldCheck } from "lucide-react";

import { meshDevice, meshRequireApproval, type MeshState } from "../api/mesh";
import { bareHost } from "../api/tailnet";
import { inviteLink, isTailnetIp, type Invite } from "../lib/consoleInvite";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { pollMesh, refreshMesh, useMesh } from "../state/mesh";
import { consoleOnTailnet, useTailnet } from "../state/tailnet";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { QrCode } from "./QrCode";
import { Toggle } from "./Toggle";

/** The sheet's body, from what it knows (render-tested on its own). */
export function InviteView({
  invite,
  consoleName,
  state,
  busy,
  error,
  copied,
  onCopy,
  onAskFirst,
  onAnswer,
}: {
  invite: Invite;
  consoleName: string;
  state: MeshState | null;
  busy: boolean;
  error: string | null;
  copied: boolean;
  onCopy: () => void;
  onAskFirst: (on: boolean) => void;
  onAnswer: (op: "allow" | "decline", id: string) => void;
}) {
  const tr = useTr();
  const link = inviteLink(invite);
  const asks = state?.asks ?? [];
  const askFirst = !!state?.requireApproval;
  return (
    <div className="flex flex-col gap-4 text-sm" data-testid="consoles-invite">
      <p className="text-[var(--color-muted)]">{tr("cs_invite_intro", { name: consoleName })}</p>
      <div className="flex flex-col items-center gap-3 sm:flex-row sm:items-start">
        <div className="shrink-0 rounded-[var(--radius-field)] bg-white p-2">
          <QrCode text={link} label={tr("cs_invite_qr")} size={176} testId="consoles-invite-qr" />
        </div>
        <dl className="grid min-w-0 flex-1 grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
          <dt className="text-[var(--color-muted)]">{tr("cs_reach_home")}</dt>
          <dd className="truncate font-mono" dir="ltr">
            {invite.home ?? "—"}
          </dd>
          <dt className="text-[var(--color-muted)]">{tr("cs_reach_tailscale")}</dt>
          <dd className="truncate font-mono" dir="ltr">
            {invite.tailnet ?? "—"}
          </dd>
        </dl>
      </div>
      <div className="flex min-w-0 items-center gap-2">
        <input
          readOnly
          value={link}
          dir="ltr"
          aria-label={tr("cs_invite_link")}
          className="min-h-10 min-w-0 flex-1 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 font-mono text-xs"
          onFocus={(e) => e.currentTarget.select()}
          data-testid="consoles-invite-link"
        />
        <Button size="sm" variant="secondary" leftIcon={copied ? <Check size={13} aria-hidden /> : <Copy size={13} aria-hidden />} onClick={onCopy}>
          {copied ? tr("copied") : tr("cs_invite_copy")}
        </Button>
      </div>
      <p className="text-xs text-[var(--color-muted)]">{tr("cs_invite_safe")}</p>
      {state ? (
        <div className="flex flex-col gap-2 border-t border-[var(--color-border)] pt-3">
          <Toggle
            checked={askFirst}
            disabled={busy}
            onChange={onAskFirst}
            label={tr("mesh_require_approval")}
            hint={askFirst ? tr("cs_invite_ask_on") : tr("cs_invite_ask_off")}
          />
          {askFirst && asks.length === 0 ? (
            <p className="flex items-center gap-2 text-xs text-[var(--color-muted)]" data-testid="consoles-invite-waiting">
              <Loader2 size={12} className="animate-spin" aria-hidden />
              {tr("cs_invite_waiting")}
            </p>
          ) : null}
          {asks.map((a) => (
            <div
              key={a.id}
              className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] bg-[var(--color-accent-soft)] px-3 py-2 text-sm"
              data-testid="consoles-invite-ask"
            >
              <ShieldCheck className="h-4 w-4 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
              <span className="min-w-0 flex-1 basis-40 [overflow-wrap:anywhere]">
                {tr("cs_ask_line", { device: a.name || a.ip || tr("mesh_another_device"), console: consoleName })}
              </span>
              <Button size="sm" variant="primary" disabled={busy} onClick={() => onAnswer("allow", a.id)}>
                {tr("cs_ask_allow")}
              </Button>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => onAnswer("decline", a.id)}>
                {tr("cs_ask_decline")}
              </Button>
            </div>
          ))}
        </div>
      ) : null}
      {error ? (
        <p role="alert" className="text-xs text-[var(--color-bad)]">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** The invite for the PS4 at `addr`: its home address, and its Tailscale one when it has one. */
export function inviteFor(name: string, addr: string, tailnetIp: string | null): Invite {
  const bare = bareHost(addr);
  return {
    name,
    home: bare && !isTailnetIp(bare) ? bare : null,
    tailnet: tailnetIp ?? (isTailnetIp(bare) ? bare : null),
  };
}

export function InviteSheet({ addr, name, onClose }: { addr: string; name: string; onClose: () => void }) {
  const tr = useTr();
  const { state } = useMesh(addr);
  const tailnet = consoleOnTailnet(useTailnet(), addr);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  // While the sheet is open the PS4's list is read often: a new device asks within seconds.
  useEffect(() => {
    void pollMesh(addr);
    const id = window.setInterval(() => {
      if (!document.hidden) void pollMesh(addr);
    }, 3000);
    return () => window.clearInterval(id);
  }, [addr]);

  const invite = inviteFor(name, addr, tailnet?.ip ?? null);
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
      await refreshMesh(addr);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("cs_invite_title", { name })} onClose={onClose}>
      <InviteView
        invite={invite}
        consoleName={name}
        state={state}
        busy={busy}
        error={error}
        copied={copied}
        onCopy={() => {
          // No clipboard on a plain-http page (the web app on the home network): say so.
          const failed = () => setError(tr("cs_invite_copy_failed"));
          if (!navigator.clipboard?.writeText) {
            failed();
            return;
          }
          void navigator.clipboard
            .writeText(inviteLink(invite))
            .then(() => {
              setCopied(true);
              window.setTimeout(() => setCopied(false), 2000);
            })
            .catch(failed);
        }}
        onAskFirst={(on) => void run(() => meshRequireApproval(addr, on))}
        onAnswer={(op, id) => void run(() => meshDevice(addr, op, id))}
      />
    </Dialog>
  );
}
