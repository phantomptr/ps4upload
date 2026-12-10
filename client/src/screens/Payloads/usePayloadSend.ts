import { useRef, useState } from "react";
import { EngineError, sendPayloadFile } from "../../api/engine";
import { logAction } from "../../lib/appLog";
import { errorText, withDetails } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { ELF_LOADER_PORT, fileName, usePayloadsStore, type RecentPayload } from "../../lib/payloads";
import { isPhoneCopy, releaseCopy } from "../../lib/pickedFiles";
import { track } from "../../state/activity";
import { useTr, type Translator } from "../../state/lang";

/** How a send went, in the user's words. */
export interface SendResult {
  ok: boolean;
  text: string;
  /** A download its site gives to web browsers only. */
  browserOnly?: boolean;
}

export interface PayloadSend {
  /** The loader port saved for this PS4. */
  port: number;
  /** The file being sent now. */
  sending: string | null;
  /** Sends one file; null when another send runs or there is no PS4. `once`: a copy made for this
   *  one send (a file picked in a browser), not kept in the recent list. */
  send: (path: string, once?: boolean) => Promise<SendResult | null>;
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

/** Sending a payload file to the PS4's loader: one at a time, on the port saved for that PS4. */
export function usePayloadSend(addr: string | null): PayloadSend {
  const tr = useTr();
  const port = usePayloadsStore((s) => (addr ? s.ports[addr] : undefined) ?? ELF_LOADER_PORT);
  const record = usePayloadsStore((s) => s.record);
  const [sending, setSending] = useState<string | null>(null);
  const busy = useRef(false);

  const send = async (path: string, once = false): Promise<SendResult | null> => {
    if (!addr || busy.current) return null;
    busy.current = true;
    setSending(path);
    logAction(`payload: send ${fileName(path)} to port ${port}`);
    const entry: RecentPayload = { path, lastSent: Date.now(), port };
    // A file picked on a phone was copied into the app for this one send: the copy goes after it,
    // so it is not kept in the recent list (sending it again means picking it again).
    const listed = !once && !isPhoneCopy(path);
    try {
      const sent = await track("payload", fileName(path), { addr, detail: String(port) }, () =>
        sendPayloadFile(addr, path, port),
      );
      if (listed) record({ ...entry, ok: true, bytes: sent.bytes });
      return { ok: true, text: tr("payloads_sent", { size: formatBytes(sent.bytes), port: sent.port }) };
    } catch (e) {
      const text = sendError(tr, e, port);
      if (listed) record({ ...entry, ok: false, error: text });
      return { ok: false, text };
    } finally {
      busy.current = false;
      setSending(null);
      releaseCopy(path);
    }
  };
  return { port, sending, send };
}
