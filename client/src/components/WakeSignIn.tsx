// Wake & sign in without a stream: the PS4 wakes and the user paired for Remote Play is signed
// in (engine wake_login.rs). When the user has a login passcode, it is asked for here and passed
// to the PS4, never kept. Works with the PS4 resting, so the helper need not run. Not tried on a
// PS4 yet.

import { useState, type FormEvent } from "react";
import { LogIn } from "lucide-react";
import { wakeLogin, wakeLoginPasscode, type WakeLoginStep } from "../api/remotePlay";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { EngineError } from "../api/engine";
import { recheckSoon } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { Button } from "./Button";

export function WakeSignIn({ addr, main = false }: { addr: string; /** What this place is for now: its main button. */ main?: boolean }) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [ask, setAsk] = useState<{ id: string; retry: boolean } | null>(null);
  const [digits, setDigits] = useState("");
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  const step = async (next: () => Promise<WakeLoginStep>) => {
    setBusy(true);
    setNote(null);
    try {
      const s = await next();
      if (s.kind === "passcode") {
        setAsk({ id: s.id, retry: s.retry });
        setDigits("");
        return;
      }
      setAsk(null);
      // Awake now: its light should say so within seconds.
      recheckSoon(addr);
      setNote(
        s.signedIn
          ? { ok: true, text: tr("power_wake_login_done") }
          : { ok: false, text: tr("power_wake_login_waits") },
      );
    } catch (e) {
      setAsk(null);
      const off = e instanceof EngineError && e.reason === "rp_off";
      const why = off ? `${tr("rp_err_rp_off")} ${tr("rps_rp_enabled_how")}` : errorText(tr, e);
      setNote({ ok: false, text: tr("power_wake_login_failed", { error: why }) });
    } finally {
      setBusy(false);
    }
  };

  const start = () => {
    logAction("power: wake and sign in");
    void step(() => wakeLogin(addr));
  };
  const send = (e: FormEvent) => {
    e.preventDefault();
    if (!ask || !/^\d{4}$/.test(digits)) return;
    void step(() => wakeLoginPasscode(ask.id, { passcode: digits }));
  };
  const cancel = () => {
    if (ask) void step(() => wakeLoginPasscode(ask.id, { cancel: true }));
  };

  return (
    <div className={`flex flex-col gap-2 ${main ? "" : "mt-3"}`} data-testid="wake-sign-in">
      <div className="flex flex-wrap items-center gap-2">
        <Button size={main ? "md" : "sm"} variant={main ? "primary" : "secondary"} loading={busy && !ask} disabled={busy || !!ask} leftIcon={<LogIn className="h-3.5 w-3.5" aria-hidden />} onClick={start}>
          {tr("power_wake_login")}
        </Button>
        <span className="text-xs text-[var(--color-muted)]">{tr("power_wake_login_hint")}</span>
      </div>
      {ask && (
        <form onSubmit={send} className="flex flex-col gap-2 rounded-[var(--radius-field)] border border-[var(--color-border)] p-3 text-sm">
          <strong>{tr("power_wake_login_passcode_title")}</strong>
          <span className="text-xs text-[var(--color-muted)]">{tr("power_wake_login_passcode_body")}</span>
          {ask.retry && <span className="text-xs text-[var(--color-bad)]">{tr("rp_passcode_retry")}</span>}
          <label className="flex max-w-xs flex-col gap-1 text-xs">
            {tr("rp_passcode_label")}
            <input
              type="password"
              inputMode="numeric"
              autoComplete="off"
              maxLength={4}
              value={digits}
              onChange={(e) => setDigits(e.target.value.replace(/\D/g, "").slice(0, 4))}
              className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
              data-testid="wake-sign-in-passcode"
              autoFocus
            />
          </label>
          <div className="flex gap-2">
            <Button type="submit" variant="primary" size="sm" loading={busy} disabled={busy || digits.length !== 4}>
              {tr("rp_passcode_send")}
            </Button>
            <Button type="button" variant="ghost" size="sm" disabled={busy} onClick={cancel}>
              {tr("cancel")}
            </Button>
          </div>
        </form>
      )}
      {note && (
        <p role={note.ok ? "status" : "alert"} className={`error-text text-sm ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
          {note.text}
        </p>
      )}
    </div>
  );
}
