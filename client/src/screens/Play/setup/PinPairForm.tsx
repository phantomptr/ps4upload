import { useEffect, useState } from "react";

import { rpReadiness, rpRegister } from "../../../api/remotePlay";
import { Button, Callout } from "../../../components";
import { logAction } from "../../../lib/appLog";
import { remotePlayErrorText } from "../../../lib/errorText";
import { accountIdToHex, accountIdToPairingB64 } from "../../../lib/remoteplay";
import { useTr } from "../../../state/lang";
import { useRpPairingStore } from "../../../state/rpPairing";
import { PairAttempts } from "./PairAttempts";

/** The PIN as typed: its digits only, at most the eight the PS4 shows. */
export function pinDigits(raw: string): string {
  return raw.replace(/\D/g, "").slice(0, 8);
}

/** Ready to pair: eight digits and a readable account id. */
export function canPairWithPin(pin: string, accountId: string): boolean {
  return pin.length === 8 && accountIdToPairingB64(accountId) !== null;
}

/** The engine wants the online ID too. */
export function needsOnlineId(e: unknown): boolean {
  return (e as { reason?: unknown } | null)?.reason === "no_online_id";
}

/**
 * Pairing with the PIN the PS4 itself shows, the console's own Remote Play pairing: Settings ›
 * Remote Play Connection Settings › Add Device shows eight digits, the user types them here and
 * the engine registers with them. The account id is the signed-in user's when the helper can read
 * it, else typed (0x… hex, decimal or base64), so it works with no helper too.
 */
export function PinPairForm({
  addr,
  accountIdB64,
  onPaired,
}: {
  addr: string;
  /** The account the console would pair, when known (the helper's reading). */
  accountIdB64?: string | null;
  onPaired?: (nickname: string | null) => void;
}) {
  const tr = useTr();
  const [pin, setPin] = useState("");
  const [account, setAccount] = useState(() => accountIdToHex(accountIdB64 ?? ""));
  /** The user typed in the account field: what the helper reads no longer goes in by itself. */
  const [typed, setTyped] = useState(false);
  /** Asked for only once the engine says it needs it (a PS4 below firmware 7.00). */
  const [onlineId, setOnlineId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  const [tries, setTries] = useState(0);

  // Another user took the PS4 (Add another PS4 user): that one is paired.
  useEffect(() => {
    const hex = accountIdToHex(accountIdB64 ?? "");
    if (hex && !typed) setAccount(hex);
  }, [accountIdB64, typed]);

  // Ask the helper once, quietly, when no account was handed in (without it the user types it).
  useEffect(() => {
    if (accountIdB64) return;
    let live = true;
    void rpReadiness(addr, { quiet: true })
      .then((r) => {
        const hex = accountIdToHex(r.accountIdB64);
        if (live && hex) setAccount((a) => a || hex);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [addr, accountIdB64]);

  const pair = async () => {
    const b64 = accountIdToPairingB64(account);
    if (pin.length !== 8 || !b64) return;
    setBusy(true);
    setError(null);
    logAction("remote play: pair");
    try {
      const r = await rpRegister(addr, pin, { accountIdB64: b64, onlineId: onlineId?.trim() || undefined });
      await useRpPairingStore.getState().refresh(addr);
      setDone(true);
      setPin("");
      onPaired?.(r.nickname || null);
    } catch (e) {
      if (needsOnlineId(e)) setOnlineId((id) => id ?? "");
      setError(remotePlayErrorText(tr, e));
    } finally {
      setBusy(false);
      setTries((n) => n + 1);
    }
  };

  return (
    <div className="space-y-2 text-sm" data-testid="pin-pair">
      <p className="text-xs text-[var(--color-muted)]">{tr("rp_pair_steps")}</p>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void pair();
        }}
      >
        <label className="flex flex-col gap-1 text-xs text-[var(--color-muted)]">
          {tr("rp_pin_pair_pin", undefined, "PIN on the PS4")}
          <input
            className="input w-36 py-1 text-center font-mono tracking-widest"
            inputMode="numeric"
            autoComplete="off"
            maxLength={9}
            placeholder="12345678"
            dir="ltr"
            value={pin}
            onChange={(e) => setPin(pinDigits(e.target.value))}
            data-testid="pin-pair-pin"
          />
        </label>
        <label className="flex min-w-0 flex-1 basis-[12rem] flex-col gap-1 text-xs text-[var(--color-muted)]">
          {tr("rp_pin_pair_account", undefined, "Account ID of the user you play as")}
          <input
            className="input py-1 font-mono"
            autoComplete="off"
            spellCheck={false}
            placeholder="0x…"
            dir="ltr"
            value={account}
            onChange={(e) => {
              setTyped(e.target.value !== "");
              setAccount(e.target.value);
            }}
            data-testid="pin-pair-account"
          />
        </label>
        {onlineId !== null && (
          <label className="flex min-w-0 flex-1 basis-[12rem] flex-col gap-1 text-xs text-[var(--color-muted)]">
            {tr("rp_pin_pair_online_id")}
            <input
              className="input py-1"
              autoComplete="off"
              spellCheck={false}
              maxLength={16}
              dir="ltr"
              value={onlineId}
              onChange={(e) => setOnlineId(e.target.value)}
              data-testid="pin-pair-online-id"
            />
          </label>
        )}
        <Button type="submit" size="sm" variant="primary" loading={busy} disabled={busy || !canPairWithPin(pin, account)} data-testid="pin-pair-go">
          {busy ? tr("rp_pairing") : tr("play_setup_pair", undefined, "Pair")}
        </Button>
      </form>
      {account.trim() === "" && (
        <p className="text-xs text-[var(--color-muted)]" data-testid="pin-pair-account-hint">
          {tr(
            "rp_pin_pair_account_hint",
            undefined,
            "With the helper running, the app fills this in. Without it, type the PSN account ID of the user you play as: hex (0x…), decimal or base64.",
          )}
        </p>
      )}
      {account.trim() !== "" && accountIdToPairingB64(account) === null && (
        <p className="text-xs text-[var(--color-bad)]">
          {tr("rp_pin_pair_bad_account", undefined, "That is not an account ID.")}
        </p>
      )}
      {error && <Callout tone="error" title={error} />}
      {done && !error && (
        <p className="text-xs text-[var(--color-good)]" data-testid="pin-pair-done">
          {tr("rp_pin_pair_done", undefined, "Paired.")}
        </p>
      )}
      <PairAttempts addr={addr} refresh={tries} />
    </div>
  );
}
