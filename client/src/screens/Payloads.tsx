import { useState } from "react";
import { FilePlus, Loader2, Send, TriangleAlert, X } from "lucide-react";
import { EngineError, sendPayloadFile } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { PayloadLibrary } from "../components/PayloadLibrary";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { logAction } from "../lib/appLog";
import { track } from "../state/activity";
import { isDesktopApp, pickPayload } from "../lib/desktop";
import { errorText, withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { isPhoneCopy, releaseCopy } from "../lib/pickedFiles";
import {
  ELF_LOADER_PORT,
  fileName,
  GOLDHEN_PORT,
  portChoice,
  usePayloadsStore,
  validPort,
  type RecentPayload,
} from "../lib/payloads";
import { useLangStore, useTr, type Translator } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** Send any .elf or .bin on this computer to the PS4's loader; the files sent stay in a list. */
export default function Payloads() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_payloads")} description={tr("payloads_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <PayloadsView key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

/** A failed send in the user's words. */
function sendError(tr: Translator, e: unknown, port: number): string {
  if (e instanceof EngineError) {
    if (e.reason === "unreachable") return withDetails(tr, "payloads_err_loader", e, { port });
    if (e.reason === "not_found") return withDetails(tr, "payloads_err_missing", e);
    if (e.reason === "bad_request") return withDetails(tr, "payloads_err_file", e);
  }
  return errorText(tr, e);
}

function PayloadsView({ addr }: { addr: string }) {
  const tr = useTr();
  const desktop = isDesktopApp();
  const recent = usePayloadsStore((s) => s.recent);
  const savedPort = usePayloadsStore((s) => s.ports[addr] ?? ELF_LOADER_PORT);
  const setPort = usePayloadsStore((s) => s.setPort);
  const record = usePayloadsStore((s) => s.record);
  const remove = usePayloadsStore((s) => s.remove);
  const [choice, setChoice] = useState(portChoice(savedPort));
  const [custom, setCustom] = useState(choice === "custom" ? String(savedPort) : "");
  const [sending, setSending] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ ok: boolean; text: string } | null>(null);

  const customPort = Number(custom);
  const port = choice === "9021" ? ELF_LOADER_PORT : choice === "9090" ? GOLDHEN_PORT : customPort;
  const portOk = validPort(port);

  const choose = (next: "9021" | "9090" | "custom") => {
    setChoice(next);
    if (next === "9021") setPort(addr, ELF_LOADER_PORT);
    else if (next === "9090") setPort(addr, GOLDHEN_PORT);
    else if (validPort(customPort)) setPort(addr, customPort);
  };

  const send = async (path: string) => {
    if (!portOk || sending) return;
    setSending(path);
    setNotice(null);
    logAction(`payload: send ${fileName(path)} to port ${port}`);
    const entry: RecentPayload = { path, lastSent: Date.now(), port };
    // A file picked on a phone was copied into the app for this one send: the copy goes after it,
    // so it is not kept in the recent list (sending it again means picking it again).
    const copy = isPhoneCopy(path);
    try {
      const sent = await track("payload", fileName(path), { addr, detail: String(port) }, () =>
        sendPayloadFile(addr, path, port),
      );
      if (!copy) record({ ...entry, ok: true, bytes: sent.bytes });
      setNotice({ ok: true, text: tr("payloads_sent", { size: formatBytes(sent.bytes), port: sent.port }) });
    } catch (e) {
      const text = sendError(tr, e, port);
      if (!copy) record({ ...entry, ok: false, error: text });
      setNotice({ ok: false, text });
    } finally {
      setSending(null);
      releaseCopy(path);
    }
  };

  const chooseAndSend = async () => {
    const path = await pickPayload(tr("payloads_pick_title"), tr("payloads_filter_name"));
    if (path) await send(path);
  };

  return (
    <>
      <Card title={tr("payloads_warn_title")}>
        <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
          <li>{tr("payloads_warn_one")}</li>
          <li>{tr("payloads_warn_9090")}</li>
          <li>{tr("payloads_warn_bin")}</li>
          <li>{tr("payloads_warn_trust")}</li>
        </ul>
        <p className="mt-3 flex items-start gap-2 text-sm text-[var(--color-muted)]">
          <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0" aria-hidden />
          {tr("payloads_untested")}
        </p>
      </Card>

      <Card title={tr("payloads_port")}>
        <fieldset className="flex flex-col gap-2 text-sm">
          <legend className="sr-only">{tr("payloads_port")}</legend>
          {(
            [
              ["9021", "payloads_port_9021"],
              ["9090", "payloads_port_9090"],
              ["custom", "payloads_port_custom"],
            ] as const
          ).map(([value, key]) => (
            <label key={value} className="flex items-center gap-2">
              <input
                type="radio"
                name="loader-port"
                value={value}
                checked={choice === value}
                onChange={() => choose(value)}
              />
              <span>{tr(key)}</span>
            </label>
          ))}
          {choice === "custom" && (
            <label className="ms-6 flex max-w-48 flex-col gap-1">
              <span className="text-[var(--color-muted)]">{tr("payloads_port_number")}</span>
              <input
                className={fieldClass}
                inputMode="numeric"
                dir="ltr"
                value={custom}
                onChange={(e) => {
                  const v = e.target.value.replace(/[^0-9]/g, "").slice(0, 5);
                  setCustom(v);
                  if (validPort(Number(v))) setPort(addr, Number(v));
                }}
              />
            </label>
          )}
          {!portOk ? (
            <p className="text-[var(--color-bad)]">{tr("payloads_port_invalid")}</p>
          ) : (
            <p className="text-[var(--color-muted)]">{tr("payloads_port_saved")}</p>
          )}
        </fieldset>
      </Card>

      <Card
        title={tr("payloads_recent")}
        actions={
          desktop && (
            <Button variant="primary" onClick={() => void chooseAndSend()} disabled={!portOk || !!sending}>
              <FilePlus className="h-4 w-4" aria-hidden />
              {tr("payloads_choose")}
            </Button>
          )
        }
      >
        {!desktop && <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("payloads_desktop_only")}</p>}
        {notice && (
          <p
            role="status"
            className={
              notice.ok
                ? "mb-3 text-sm text-[var(--color-good)]"
                : "mb-3 text-sm text-[var(--color-bad)]"
            }
          >
            {notice.text}
          </p>
        )}
        {recent.length === 0 ? (
          <p className="text-sm text-[var(--color-muted)]">{tr("payloads_recent_empty")}</p>
        ) : (
          <ul className="flex flex-col divide-y divide-[var(--color-border)]">
            {recent.map((r) => (
              <RecentRow
                key={r.path}
                item={r}
                sending={sending === r.path}
                canSend={desktop && portOk && !sending}
                onSend={() => void send(r.path)}
                onRemove={() => remove(r.path)}
              />
            ))}
          </ul>
        )}
      </Card>

      <PayloadLibrary onSend={(path) => void send(path)} canSend={portOk && !sending} />
    </>
  );
}

function RecentRow({
  item,
  sending,
  canSend,
  onSend,
  onRemove,
}: {
  item: RecentPayload;
  sending: boolean;
  canSend: boolean;
  onSend: () => void;
  onRemove: () => void;
}) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const when = item.lastSent ? new Date(item.lastSent).toLocaleString(lang) : "";
  const last =
    item.lastSent === undefined
      ? ""
      : item.ok
        ? tr("payloads_last_ok", { when, port: item.port ?? "", size: formatBytes(item.bytes ?? 0) })
        : tr("payloads_last_failed", { when, port: item.port ?? "", error: item.error ?? "" });
  return (
    <li className="flex flex-wrap items-center gap-3 py-3">
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium" dir="ltr">
          {fileName(item.path)}
        </p>
        <p className="truncate text-xs text-[var(--color-muted)]" dir="ltr" title={item.path}>
          {item.path}
        </p>
        {last && (
          <p className={item.ok ? "text-xs text-[var(--color-muted)]" : "text-xs text-[var(--color-bad)]"}>
            {last}
          </p>
        )}
      </div>
      <Button onClick={onSend} disabled={!canSend}>
        {sending ? (
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
        ) : (
          <Send className="h-4 w-4" aria-hidden />
        )}
        {sending ? tr("payloads_sending") : tr("payloads_send")}
      </Button>
      <Button variant="ghost" onClick={onRemove} disabled={sending} title={tr("payloads_remove")} aria-label={tr("payloads_remove")}>
        <X className="h-4 w-4" aria-hidden />
      </Button>
    </li>
  );
}
