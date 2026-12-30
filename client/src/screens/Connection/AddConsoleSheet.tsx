// "Add a PS4": what is found on the home network and on Tailscale, an invite from another device,
// and a typed address. The PS4 added is picked, so its card is the one open on the page.

import { useRef, useState, type FormEvent, type ReactNode } from "react";
import { Plus } from "lucide-react";

import { Button, Dialog } from "../../components";
import { FirstStepsLink } from "../../components/FirstStepsLink";
import { FindButton, FoundConsoles } from "../../components/FoundConsoles";
import { FoundOnTailscale } from "../../components/tailscale/FoundOnTailscale";
import { checkConsoleAddress } from "../../lib/consoleAddress";
import { inviteAddr, parseInvite, type Invite } from "../../lib/consoleInvite";
import { useConsolesStore } from "../../state/consoles";
import { useAutoScan } from "../../state/discover";
import { useTr } from "../../state/lang";
import { useTailnetStore } from "../../state/tailnet";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** How an invite link starts, in every language. */
const INVITE_START = "ps4upload://console?…";

function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">{title}</h3>
        {action}
      </div>
      {children}
    </section>
  );
}

export function AddConsoleSheet({
  invite: opened,
  firstRun,
  typing,
  onClose,
}: {
  /** An invite link opened in the app: the sheet starts filled in with it. */
  invite: Invite | null;
  /** No PS4 is on the list yet. */
  firstRun: boolean;
  /** Opened by an "Add a PS4" button: the address field is ready to type in. */
  typing: boolean;
  onClose: () => void;
}) {
  const tr = useTr();
  const add = useConsolesStore((s) => s.add);
  const [invite, setInvite] = useState<Invite | null>(opened);
  const [pasted, setPasted] = useState("");
  const [addr, setAddr] = useState(() => (opened ? inviteAddr(opened) : ""));
  const [name, setName] = useState(() => opened?.name ?? "");
  const [error, setError] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  // Also in TV mode: here finding one is what was asked for.
  useAutoScan(true);

  const take = (inv: Invite) => {
    setInvite(inv);
    setAddr(inviteAddr(inv));
    if (inv.name) setName(inv.name);
    setError(null);
  };
  /** An invite link pasted in either field fills in the address and the name. */
  const typed = (text: string) => {
    const inv = parseInvite(text);
    if (inv) return take(inv);
    setAddr(text);
    // Another address is another PS4: the invite's Tailscale one is not for it.
    setInvite(null);
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const check = checkConsoleAddress(addr);
    if (!check.ok) {
      setError(check.reason === "empty" ? tr("addr_empty") : tr("addr_invalid"));
      return;
    }
    add(check.addr, name);
    // How to reach it away from home, as the invite said.
    if (invite?.home && invite.tailnet) {
      void useTailnetStore
        .getState()
        .run("remember", { host: check.addr, ip: invite.tailnet, name })
        .catch(() => undefined);
    }
    onClose();
  };

  return (
    <Dialog title={tr("add_console")} wide="form" onClose={onClose} initialFocusRef={typing || opened ? field : undefined}>
      <div className="flex flex-col gap-6 text-sm" data-testid="consoles-add">
        {firstRun && (
          <div>
            <p className="text-[var(--color-muted)]">{tr("cs_add_first_run_v2")}</p>
            <FirstStepsLink />
          </div>
        )}

        <Section title={tr("cs_add_scan_title")} action={<FindButton />}>
          <p className="text-xs text-[var(--color-muted)]">{tr("find_consoles_hint")}</p>
          <FoundConsoles
            onAdd={(f) => {
              add(f.addr, f.name);
              onClose();
            }}
          />
          <FoundOnTailscale onAdded={onClose} />
        </Section>

        <Section title={tr("cs_add_invite_title")}>
          <p className="text-xs text-[var(--color-muted)]">{tr("cs_add_invite_hint")}</p>
          <input
            className={`${fieldClass} font-mono`}
            value={pasted}
            onChange={(e) => {
              setPasted(e.target.value);
              const inv = parseInvite(e.target.value);
              if (inv) take(inv);
            }}
            placeholder={INVITE_START}
            aria-label={tr("cs_add_paste")}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            dir="ltr"
            data-testid="consoles-invite-paste"
          />
          {pasted.trim() !== "" && !parseInvite(pasted) && (
            <p role="alert" className="text-xs text-[var(--color-bad)]">
              {tr("cs_add_invite_bad")}
            </p>
          )}
          {invite && (
            <p className="text-[var(--color-accent-bright)]" role="status" data-testid="invite-received">
              {tr("cs_invite_received", { name: invite.name || tr("ps4_default_name") })}
            </p>
          )}
        </Section>

        <Section title={tr("cs_add_type_title")}>
          <form onSubmit={submit} className="flex flex-col gap-3 sm:flex-row sm:items-start" noValidate>
            <label className="flex flex-1 flex-col gap-1">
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
                ref={field}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? "add-console-error" : undefined}
                dir="ltr"
              />
            </label>
            <label className="flex flex-1 flex-col gap-1">
              <span className="text-[var(--color-muted)]">{tr("console_name_optional")}</span>
              <input className={fieldClass} value={name} onChange={(e) => setName(e.target.value)} maxLength={40} />
            </label>
            <Button type="submit" variant={invite ? "primary" : "secondary"} className="sm:mt-6" leftIcon={<Plus className="h-4 w-4" aria-hidden />}>
              {tr("add")}
            </Button>
          </form>
          {error && (
            <p id="add-console-error" role="alert" className="text-[var(--color-bad)]">
              {error}
            </p>
          )}
        </Section>
      </div>
    </Dialog>
  );
}
