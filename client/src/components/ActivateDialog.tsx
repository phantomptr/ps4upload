import { useState } from "react";
import { activateUser, type Ps4User } from "../api/engine";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Toggle } from "./Toggle";
import { keepAccountId } from "../lib/accountIdMemory";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { errorWords, useActivity } from "../state/activity";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** Gives a local user an account ID (made up when none is typed), after saying what is written: on
 *  Accounts, and in Play › Set up for the user the PS4 is on. */
export function ActivateDialog({
  addr,
  user,
  onClose,
  onDone,
}: {
  addr: string;
  user: Pick<Ps4User, "slot" | "userId" | "name" | "accountId">;
  onClose: () => void;
  onDone: (notice: string) => void;
}) {
  const tr = useTr();
  const [id, setId] = useState("");
  const [replace, setReplace] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const hasId = !!user.accountId;
  const idOk = id.trim() === "" || /^[0-9a-fA-F]{16}$/.test(id.trim());
  const go = async () => {
    setBusy(true);
    setError(null);
    logAction(`users: activate slot ${user.slot}`);
    const { start, finish } = useActivity.getState();
    const act = start("account_activate", user.name || `slot ${user.slot}`, { addr });
    try {
      const r = await activateUser(addr, user.slot, id.trim() || undefined, replace, undefined, user.userId);
      finish(act, "done");
      // Kept, so Play › Set up can put the same one back if a restart drops it.
      keepAccountId(addr, user.userId, r.accountId, user.name);
      onDone(tr("users_activated_done", { name: user.name, id: r.accountId }));
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setError(errorText(tr, e));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("users_activate_title", { name: user.name })} onClose={onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <p>{tr("users_activate_confirm")}</p>
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("users_account_id")}</span>
          <input
            className={`${fieldClass} font-mono`}
            value={id}
            onChange={(e) => setId(e.target.value)}
            placeholder={tr("users_account_id_placeholder")}
            maxLength={16}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
            aria-invalid={idOk ? undefined : true}
          />
        </label>
        {hasId && <Toggle checked={replace} onChange={setReplace} label={tr("users_replace")} hint={tr("users_replace_hint")} />}
        <p className="text-xs text-[var(--color-muted)]">{tr("users_untested")}</p>
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button variant="danger" disabled={busy || !idOk || (hasId && !replace)} onClick={() => void go()}>
            {tr("users_activate")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
