// A screen goes through these lists as they come. An answer without one (null, an older engine, a
// proxy's page) took the whole window down with it.
import { afterEach, describe, expect, it, vi } from "vitest";
import { goLiveApi } from "../lib/goLive";
import { listAlerts } from "./alerts";
import { homeAssistant } from "./homeAssistant";
import { receiveGet, receiveUseCheats, shareGet, shareList } from "./share";
import { appTailnetStatus, tailnetConsoles, tailnetStatus } from "./tailnet";

const answers = (body: unknown) =>
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(JSON.stringify(body), { status: 200 })),
  );
afterEach(() => vi.unstubAllGlobals());

const lists: [string, () => Promise<unknown>][] = [
  ["alerts", () => listAlerts()],
  ["Home Assistant's PS4s", async () => (await homeAssistant()).consoles],
  ["shares", async () => (await shareList()).shares],
  ["received", async () => (await shareList()).receives],
  ["the share history", async () => (await shareList()).history],
  ["a share's requests", async () => (await shareGet("a")).requests],
  ["what is offered", async () => (await receiveGet("a")).items],
  ["what was received", async () => (await receiveGet("a")).received],
  ["a share's uploads", () => receiveUseCheats("a", "b", "192.0.2.10")],
  ["the PS4's Tailscale devices", async () => (await tailnetStatus("192.0.2.10")).peers],
  ["this device's Tailscale devices", async () => (await appTailnetStatus()).peers],
  ["PS4s on Tailscale", () => tailnetConsoles()],
];

describe("a list the engine does not give", () => {
  it.each(lists)("%s: none, instead of an answer no screen can show", async (_name, ask) => {
    for (const body of [null, {}, [], { targets: {}, shares: {}, requests: null, items: "x", peers: {} }]) {
      answers(body);
      expect(await ask()).toEqual([]);
    }
  });

  it("a list comes through, also inside a share", async () => {
    answers({ shares: [{ id: "a", requests: [{ request: 1, wants: ["x"] }] }], receives: [{ id: "b" }], history: [{ name: "Lee", items: ["y"] }] });
    expect(await shareList()).toEqual({
      shares: [{ id: "a", requests: [{ request: 1, wants: ["x"], wants_names: [] }] }],
      receives: [{ id: "b", items: [], accepted: [], received: [] }],
      history: [{ name: "Lee", items: ["y"] }],
    });
    answers({ state: "running", peers: [{ ip: "100.64.0.1" }] });
    expect(await tailnetStatus("192.0.2.10")).toEqual({ state: "running", peers: [{ ip: "100.64.0.1" }] });
  });

  it("Go live: no status is an error the panel shows; one without its lists has none", async () => {
    for (const body of [null, {}]) {
      answers(body);
      await expect(goLiveApi.status()).rejects.toMatchObject({ code: "bad_response" });
    }
    answers({ ffmpeg: { installed: true } });
    expect(await goLiveApi.status()).toEqual({ ffmpeg: { installed: true }, presets: [], destinations: [] });
  });
});
