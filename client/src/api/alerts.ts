// Alerts sent to the person's phone (engine alerts.rs, /api/alerts). The engine keeps them and
// sends them with no window open; where they go is a secret it never gives back.

import { request, type RequestOptions } from "./engine";

export const ALERT_EVENTS = [
  "install_done",
  "install_failed",
  "transfer_done",
  "transfer_failed",
  "backup_done",
  "backup_failed",
  "too_hot",
  "automation_done",
  "automation_failed",
  "reminder",
  "friend_asks",
] as const;
export type AlertEvent = (typeof ALERT_EVENTS)[number];

export const ALERT_KINDS = ["ntfy", "discord", "telegram", "webhook"] as const;
export type AlertKind = (typeof ALERT_KINDS)[number];

/** Minutes since midnight where the person is. */
export interface QuietHours {
  from_min: number;
  to_min: number;
  utc_offset_min: number;
  /** IANA name, so the hours stay right after the clocks change. */
  zone?: string;
}

export interface AlertTarget {
  id: string;
  kind: AlertKind;
  name: string;
  enabled: boolean;
  events: AlertEvent[];
  quiet?: QuietHours;
}

export interface AlertInput {
  kind?: AlertKind;
  name?: string;
  enabled?: boolean;
  events?: AlertEvent[];
  /** The messages in the app's language, with {name}, {ps4} and {why}; the engine fills them in. */
  texts?: Record<string, string>;
  quiet?: QuietHours | null;
  url?: string;
  token?: string;
  chat?: string;
}

const PATH = "/api/alerts";
const one = (id: string) => `${PATH}/${encodeURIComponent(id)}`;

export async function listAlerts(opts?: RequestOptions): Promise<AlertTarget[]> {
  const r = await request<{ targets?: unknown } | null>(PATH, opts);
  return Array.isArray(r?.targets) ? (r.targets as AlertTarget[]) : [];
}
export const addAlert = (a: AlertInput, opts?: RequestOptions) =>
  request<AlertTarget>(PATH, { method: "POST", json: a, ...opts });
export const changeAlert = (id: string, a: AlertInput, opts?: RequestOptions) =>
  request<AlertTarget>(one(id), { method: "POST", json: a, ...opts });
export const removeAlert = (id: string, opts?: RequestOptions) =>
  request<unknown>(one(id), { method: "DELETE", ...opts });
/** The engine waits up to 15 s for the service. */
export const testAlert = (id: string, opts?: RequestOptions) =>
  request<unknown>(`${one(id)}/test`, { method: "POST", json: {}, timeoutMs: 20000, ...opts });

/** "22:30" → 1350; null for anything else. */
export function minutesOf(hhmm: string): number | null {
  const m = /^(\d\d):(\d\d)$/.exec(hhmm);
  if (!m || Number(m[1]) > 23 || Number(m[2]) > 59) return null;
  return Number(m[1]) * 60 + Number(m[2]);
}
export function hhmmOf(min: number): string {
  return `${String(Math.floor(min / 60)).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`;
}

/** This device's time zone ("Europe/Berlin"), or "" when it does not say. */
export function thisZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "";
  } catch {
    return "";
  }
}
