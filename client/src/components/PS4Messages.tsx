import { useCallback, useEffect, useState } from "react";
import { RefreshCw, Send, Trash2 } from "lucide-react";
import {
  TOAST_MAX_CHARS,
  clearHelperNotifications,
  listHelperNotifications,
  needsNewerHelper,
  sendToast,
  type HelperNotification,
} from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** Send a message to the PS4's screen, and the notifications the helper showed there. */
export function PS4Messages({ addr }: { addr: string }) {
  const tr = useTr();
  const [text, setText] = useState("");
  const [list, setList] = useState<HelperNotification[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [unsupported, setUnsupported] = useState(false);
  const { confirm, dialog } = useConfirm();

  const fail = useCallback(
    (e: unknown) => {
      if (needsNewerHelper(e)) setUnsupported(true);
      else setError(errorText(tr, e));
    },
    [tr],
  );

  const load = useCallback(async () => {
    setError(null);
    try {
      setList(await listHelperNotifications(addr));
    } catch (e) {
      fail(e);
    }
  }, [addr, fail]);

  useEffect(() => {
    void load();
  }, [load]);

  const send = async () => {
    const t = text.trim();
    if (!t) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    logAction("messages: send a message to the PS4");
    try {
      await sendToast(addr, t);
      setText("");
      setNotice(tr("msg_sent"));
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const clear = async () => {
    const ok = await confirm({
      title: tr("msg_clear_title"),
      body: tr("msg_clear_body", { n: list?.length ?? 0 }),
      danger: true,
      confirmLabel: tr("msg_clear"),
    });
    if (!ok) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await clearHelperNotifications(addr);
      await load();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      title={tr("msg_title")}
      actions={
        <>
          <Button variant="ghost" onClick={() => void load()} disabled={busy || unsupported}>
            <RefreshCw className="h-4 w-4" aria-hidden />
            {tr("refresh")}
          </Button>
          <Button variant="ghost" onClick={() => void clear()} disabled={busy || unsupported || !list?.length}>
            <Trash2 className="h-4 w-4" aria-hidden />
            {tr("msg_clear")}
          </Button>
        </>
      }
    >
      {unsupported ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("msg_unsupported")}</p>
      ) : (
        <div className="flex flex-col gap-3 text-sm">
          <p className="text-[var(--color-muted)]">{tr("msg_hint")}</p>
          <form
            className="flex flex-col gap-2 sm:flex-row"
            onSubmit={(e) => {
              e.preventDefault();
              void send();
            }}
          >
            <input
              className={fieldClass}
              value={text}
              maxLength={TOAST_MAX_CHARS}
              onChange={(e) => setText(e.target.value)}
              placeholder={tr("msg_placeholder")}
              aria-label={tr("msg_placeholder")}
            />
            <Button type="submit" variant="primary" disabled={busy || !text.trim()}>
              <Send className="h-4 w-4" aria-hidden />
              {tr("msg_send")}
            </Button>
          </form>
          {notice && <p className="text-[var(--color-good)]">{notice}</p>}
          {error && (
            <p role="alert" className="error-text text-[var(--color-bad)]">
              {error}
            </p>
          )}
          <h3 className="font-medium">{tr("msg_shown_title")}</h3>
          {list === null ? (
            !error && <p className="text-[var(--color-muted)]">{tr("checking")}</p>
          ) : list.length === 0 ? (
            <p className="text-[var(--color-muted)]">{tr("msg_none")}</p>
          ) : (
            <ul className="flex flex-col divide-y divide-[var(--color-border)]">
              {[...list].reverse().map((n) => (
                <li key={n.seq} className="flex flex-wrap gap-x-3 py-2">
                  <span className="text-xs text-[var(--color-muted)] tabular-nums">
                    {n.time > 0 ? formatDate(n.time * 1000) : ""}
                  </span>
                  <span className="min-w-0 flex-1 break-words">{n.text}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {dialog}
    </Card>
  );
}
