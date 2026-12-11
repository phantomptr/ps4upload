// The Console screen's smaller parts over the engine's API (components/ConsoleHwCards.tsx). An
// older helper: 501 `unsupported` (needsNewerHelper).

import { request, type RequestOptions } from "./engine";

const q = encodeURIComponent;

function obj(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" ? (v as Record<string, unknown>) : {};
}
const text = (v: unknown) => (typeof v === "string" ? v : "");
const count = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : null);

export interface NetInterface {
  name: string;
  up: boolean;
  /** 0: not read. */
  mtu: number;
  mac: string;
  ipv4: string;
}

export function parseInterfaces(v: unknown): NetInterface[] {
  const list = obj(v).interfaces;
  return (Array.isArray(list) ? list : [])
    .map(obj)
    .filter((i) => text(i.name))
    .map((i) => ({ name: text(i.name), up: i.up === true, mtu: count(i.mtu) ?? 0, mac: text(i.mac), ipv4: text(i.ipv4) }));
}

export async function getInterfaces(addr: string, opts?: RequestOptions): Promise<NetInterface[]> {
  return parseInterfaces(await request(`/api/ps4/net/interfaces?addr=${q(addr)}`, opts));
}

/** The PS4's own counters; null: not read. */
export interface Telemetry {
  status: "ok" | "partial" | "calls_failed" | "unsupported_firmware";
  operatingSeconds: number | null;
  bootCycles: number | null;
  thermalAlerts: number | null;
  powerUpCause: number | null;
}

export function parseTelemetry(v: unknown): Telemetry {
  const o = obj(v);
  const known = ["ok", "partial", "calls_failed"] as const;
  return {
    status: known.find((s) => s === o.status) ?? "unsupported_firmware",
    operatingSeconds: count(o.operating_seconds),
    bootCycles: count(o.boot_cycles),
    thermalAlerts: count(o.thermal_alert_flags),
    powerUpCause: count(o.power_up_cause),
  };
}

export async function getTelemetry(addr: string, opts?: RequestOptions): Promise<Telemetry> {
  return parseTelemetry(await request(`/api/ps4/power/telemetry?addr=${q(addr)}`, opts));
}

export type PeripheralAction = "beep" | "eject_disc" | "bd_power_off" | "bd_power_on";

export async function peripheral(addr: string, action: PeripheralAction, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/peripheral", { method: "POST", json: { addr, action }, ...opts });
}

/** Sets the PS4's clock to the engine's computer's. */
export async function syncClock(addr: string, opts?: RequestOptions): Promise<void> {
  await request("/api/ps4/time/sync", { method: "POST", json: { addr }, ...opts });
}
