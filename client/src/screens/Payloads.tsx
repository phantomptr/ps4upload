import { useEffect, useRef, useState, type FormEvent } from "react";
import { useSearchParams } from "react-router";
import { FilePlus, Loader2, PackageOpen, Send, TriangleAlert, Upload, X, Layers, Library, Rocket, Server, type LucideIcon } from "lucide-react";
import { EngineError, sendPayloadFile } from "../api/engine";
import { BrowserPick } from "../components/BrowserPick";
import { PayloadPlaylist } from "../components/PayloadPlaylist";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { EmptyState, Tabs, tabId } from "../components";
import { PayloadLibrary } from "../components/PayloadLibrary";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { logAction } from "../lib/appLog";
import { track } from "../state/activity";
import { isDesktopApp, pickPayload } from "../lib/desktop";
import { errorText, withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { isPhoneCopy, releaseCopy } from "../lib/pickedFiles";
import {
  droppedPayload,
  ELF_LOADER_PORT,
  fileName,
  PAYLOAD_TABS,
  payloadTab,
  GOLDHEN_PORT,
  portChoice,
  usePayloadsStore,
  validPort,
  type PayloadTab,
  type RecentPayload,
} from "../lib/payloads";
import { useLangStore, useTr, type Translator } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { PortList, ProcessList } from "./Processes";
import { formatDate } from "../lib/formatDate";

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
  const [params, setParams] = useSearchParams();
  const tab = payloadTab(params.get("tab"));
  const setTab = (next: string) =>
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        if (next === "send") q.delete("tab");
        else q.set("tab", next);
        return q;
      },
      { replace: true },
    );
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
    setSending(path);
    setNotice(null);
    logAction(`payload: send ${fileName(path)} to port ${port}`);
    const entry: RecentPayload = { path, lastSent: Date.now(), port };
    // A file picked on a phone was copied into the app for this one send: the copy goes after it,
    // so it is not kept in the recent list (sending it again means picking it again).
    const copy = once || isPhoneCopy(path);
    try {
      const sent = await track("payload", fileName(path), { addr, detail: String(port) }, () =>
        sendPayloadFile(addr, path, port),
      );
      if (!copy) record({ ...entry, ok: true, bytes: sent.bytes });
      setNotice({ ok: true, text: tr("payloads_sent", { size: formatBytes(sent.bytes), port: sent.port }) });
      return true;
    } catch (e) {
      const text = sendError(tr, e, port);
      if (!copy) record({ ...entry, ok: false, error: text });
      setNotice({ ok: false, text });
      return false;
    } finally {
      setSending(null);
      releaseCopy(path);
    }
  };

  // A .elf or .bin dropped on the window (desktop app, Send tab) is sent at once.
  const sendRef = useRef(send);
  const trRef = useRef(tr);
  useEffect(() => {
    sendRef.current = send;
    trRef.current = tr;
  });
  useEffect(() => {
    if (!desktop || tab !== "send") return;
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
  }, [desktop, tab]);

  const chooseAndSend = async () => {
    const path = await pickPayload(tr("payloads_pick_title"), tr("payloads_filter_name"));
    if (path) await send(path);
  };

  const tabLabels: Record<PayloadTab, string> = {
    send: tr("payloads_tab_send"),
    library: tr("payloads_tab_library"),
    sources: tr("payloads_tab_sources"),
    running: tr("payloads_tab_running"),
  };
  const tabIcons: Record<PayloadTab, LucideIcon> = { send: Rocket, library: Library, sources: Server, running: Layers };
  return (
    <>
      <Tabs
        tabs={PAYLOAD_TABS.map((id) => ({ id, label: tabLabels[id], icon: tabIcons[id] }))}
        value={tab}
        onChange={setTab}
        ariaLabel={tr("payloads_tabs")}
        idPrefix="payloads"
        panelId="payloads-panel"
      />
      <div
        id="payloads-panel"
        role="tabpanel"
        aria-labelledby={tabId("payloads", tab)}
        className="flex flex-col gap-4"
      >
      {tab === "running" && <RunningTab addr={addr} />}
      {tab === "send" && (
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
      <PayloadPlaylist recent={recent.map((r) => r.path)} canSend={portOk && !sending} send={(path) => send(path)} />

      </>
      )}
      {(tab === "library" || tab === "sources") && notice && (
        <p role="status" className={notice.ok ? "text-sm text-[var(--color-good)]" : "text-sm text-[var(--color-bad)]"}>
          {notice.text}
        </p>
      )}
      {(tab === "library" || tab === "sources") && (
        <PayloadLibrary show={tab} onSend={(path) => void send(path)} canSend={portOk && !sending} />
      )}
      </div>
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

/** Payloads › Running: what runs on the PS4 now and the ports it holds (the Processes screen). */
function RunningTab({ addr }: { addr: string }) {
  const ps4 = useSelectedConsole();
  if (!ps4 || ps4.addr !== addr) return null;
  return (
    <>
      <ProcessList ps4={ps4} />
      <PortList ps4={ps4} />
    </>
  );
}
