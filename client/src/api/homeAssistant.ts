// The PS4s in Home Assistant through the person's MQTT broker (engine home_assistant.rs).

import { request, type RequestOptions } from "./engine";

export interface HomeAssistantView {
  enabled: boolean;
  host: string;
  port: number;
  user: string;
  /** The password itself never comes back. */
  has_password: boolean;
  /** Home Assistant may wake a PS4 and put it in rest mode. */
  control: boolean;
  connected: boolean;
  /** Why it is not connected; empty when it is, or when it is off. */
  error: string;
  /** The PS4s Home Assistant knows of. */
  consoles: string[];
}

/** What the entities are called in Home Assistant. */
export type HomeAssistantWords = Record<"state" | "game" | "cpu" | "soc" | "wake" | "rest", string>;

export type HomeAssistantPatch = Partial<
  Pick<HomeAssistantView, "enabled" | "host" | "port" | "user" | "control"> & { password: string; words: HomeAssistantWords }
>;

const PATH = "/api/home-assistant";

/** Every field there, whatever the engine left out: Settings is one screen, and a missing one here
 *  took all of it down. */
function whole(answer: Partial<HomeAssistantView> | null): HomeAssistantView {
  const b = answer ?? {};
  return {
    enabled: b.enabled === true,
    host: b.host ?? "",
    port: b.port ?? 1883,
    user: b.user ?? "",
    has_password: b.has_password === true,
    control: b.control === true,
    connected: b.connected === true,
    error: b.error ?? "",
    consoles: Array.isArray(b.consoles) ? b.consoles : [],
  };
}

export const homeAssistant = async (opts?: RequestOptions) =>
  whole(await request<Partial<HomeAssistantView>>(PATH, opts));

export const setHomeAssistant = async (patch: HomeAssistantPatch, opts?: RequestOptions) =>
  whole(await request<Partial<HomeAssistantView>>(PATH, { method: "PUT", json: patch, ...opts }));
