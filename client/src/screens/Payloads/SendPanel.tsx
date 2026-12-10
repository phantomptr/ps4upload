import { useEffect, useRef, useState, type FormEvent } from "react";
import { FilePlus, Loader2, PackageOpen, Send, TriangleAlert, Upload, X } from "lucide-react";
import { BrowserPick } from "../../components/BrowserPick";
import { PayloadPlaylist } from "../../components/PayloadPlaylist";
import { Button } from "../../components/Button";
import { Card } from "../../components/Card";
import { EmptyState } from "../../components";
import { isDesktopApp, pickPayload } from "../../lib/desktop";
import { formatBytes } from "../../lib/format";
import { formatDate } from "../../lib/formatDate";
import {
  droppedPayload,
  ELF_LOADER_PORT,
  fileName,
  GOLDHEN_PORT,
  portChoice,
  usePayloadsStore,
  validPort,
  type RecentPayload,
} from "../../lib/payloads";
import { useLangStore, useTr } from "../../state/lang";
import { sendPayload, type PayloadSend, type SendResult } from "./usePayloadSend";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** Payloads › Send payload: any .elf or .bin on this computer to the PS4's loader; the files sent
 *  stay in a list. */
export default function SendPanel({ addr, sender }: { addr: string; sender: PayloadSend }) {
  const tr = useTr();
  const desktop = isDesktopApp();
  const recent = usePayloadsStore((s) => s.recent);
  const setPort = usePayloadsStore((s) => s.setPort);
  const remove = usePayloadsStore((s) => s.remove);
  const { port: savedPort, sending } = sender;
  const [choice, setChoice] = useState(portChoice(savedPort));
  const [custom, setCustom] = useState(choice === "custom" ? String(savedPort) : "");
  const [notice, setNotice] = useState<SendResult | null>(null);
  const [dragOver, setDragOver] = useState(false);

  const customPort = Number(custom);
  const port = choice === "9021" ? ELF_LOADER_PORT : choice === "9090" ? GOLDHEN_PORT : customPort;
  const portOk = validPort(port);

  const choose = (next: "9021" | "9090" | "custom") => {
    setChoice(next);
    if (next === "9021") setPort(addr, ELF_LOADER_PORT);
    else if (next === "9090") setPort(addr, GOLDHEN_PORT);
    else if (validPort(customPort)) setPort(addr, customPort);
  };

  /** `once`: a copy made for this one send (a file picked in a browser), not kept in the list. */
  const send = async (path: string, once = false): Promise<boolean> => {
    if (!portOk || sending) return false;
    setNotice(null);
    const result = await sender.send(path, once);
    setNotice(result);
    return result?.ok ?? false;
  };

  // A .elf or .bin dropped on the window (desktop app) is sent at once.
  const sendRef = useRef(send);
  const trRef = useRef(tr);
  useEffect(() => {
    sendRef.current = send;
    trRef.current = tr;
  });
  useEffect(() => {
    if (!desktop) return;
    let unlisten: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          const p = event.payload;
          if (p.type === "enter" || p.type === "over") setDragOver(true);
          else if (p.type === "leave") setDragOver(false);
          else if (p.type === "drop") {
            setDragOver(false);
            const path = droppedPayload(p.paths);
            if (path) void sendRef.current(path);
            else setNotice({ ok: false, text: trRef.current("payloads_drop_wrong") });
          }
        }),
      )
      .then((fn) => {
        if (gone) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // No drag and drop then; the button still works.
      });
    return () => {
      gone = true;
      unlisten?.();
      setDragOver(false);
    };
  }, [desktop]);

  const chooseAndSend = async () => {
    const path = await pickPayload(tr("payloads_pick_title"), tr("payloads_filter_name"));
    if (path) await send(path);
  };

  return (
    <>
      {dragOver && (
        <div className="pointer-events-none fixed inset-0 z-30 flex items-center justify-center bg-black/40">
          <div className="surface-panel px-6 py-4 text-base font-semibold">{tr("payloads_drop_here")}</div>
        </div>
      )}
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
        {!desktop && (
          <div className="mb-4 flex flex-col gap-3">
            <p className="text-sm text-[var(--color-muted)]">{tr("payloads_web_hint")}</p>
            <BrowserPick
              accept=".elf,.bin,.ELF,.BIN"
              onStaged={(st) => {
                const path = droppedPayload(st.paths);
                if (path) void send(path, true);
                else setNotice({ ok: false, text: tr("payloads_drop_wrong") });
              }}
            />
            <SendByPath disabled={!portOk || !!sending} onSend={(p) => void send(p)} />
          </div>
        )}
        {desktop && (
          <p className="mb-3 flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Upload className="h-4 w-4 shrink-0" aria-hidden />
            {tr("payloads_drop_hint")}
          </p>
        )}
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
          <EmptyState icon={PackageOpen} title={tr("payloads_recent_empty")} />
        ) : (
          <ul className="flex flex-col divide-y divide-[var(--color-border)]">
            {recent.map((r) => (
              <RecentRow
                key={r.path}
                item={r}
                sending={sending === r.path}
                canSend={portOk && !sending}
                onSend={() => void send(r.path)}
                onRemove={() => remove(r.path)}
              />
            ))}
          </ul>
        )}
      </Card>
      {/* The playlist goes on when this screen is left, so it sends by itself (not through this
          panel, which may be gone): to the port saved for this PS4 when it started. */}
      <PayloadPlaylist
        addr={addr}
        recent={recent.map((r) => r.path)}
        canSend={portOk && !sending}
        send={async (path) => (await sendPayload(tr, addr, port, path))?.ok ?? false}
      />
    </>
  );
}

/** In a browser: type the path of a payload on the computer PS4Upload runs on. */
function SendByPath({ disabled, onSend }: { disabled: boolean; onSend: (path: string) => void }) {
  const tr = useTr();
  const [value, setValue] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const v = value.trim();
    if (!v) return;
    onSend(v);
    setValue("");
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-2 sm:flex-row sm:items-end">
      <label className="flex flex-1 flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("browser_pick_by_path")}</span>
        <input
          className={`${fieldClass} w-full`}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          autoComplete="off"
          spellCheck={false}
          dir="ltr"
        />
      </label>
      <Button type="submit" disabled={disabled || !value.trim()}>
        <Send className="h-4 w-4" aria-hidden />
        {tr("payloads_send")}
      </Button>
    </form>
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
  const when = item.lastSent ? formatDate(item.lastSent, "datetime", lang) : "";
  const last =
    item.lastSent === undefined
      ? ""
      : item.ok
        ? tr("payloads_last_ok", { when, port: item.port ?? "", size: formatBytes(item.bytes ?? 0) })
        : tr("payloads_last_failed", { when, port: item.port ?? "", error: item.error ?? "" });
  return (
    <li className="flex flex-wrap items-center gap-3 py-3">
      <div className="min-w-0 flex-[1_1_12rem]">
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
