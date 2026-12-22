import { beforeEach, describe, expect, it, vi } from "vitest";
import { sendHelperTo, setHelperSendAsker, useLoaderHelp } from "./helperSend";
import { useMeshStore } from "./mesh";
import { usePairing } from "./pairing";

const A = "192.0.2.10";
let calls: string[] = [];
let status: unknown;
let mesh: unknown;
let confirmed = true;
let loaderClosed = false;
const confirm = vi.fn(async (o: { title: string }) => (void o, confirmed));
const alert = vi.fn(async () => undefined);

beforeEach(() => {
  calls = [];
  confirmed = true;
  loaderClosed = false;
  mesh = {};
  useLoaderHelp.setState({ ps4: null });
  confirm.mockClear();
  alert.mockClear();
  useMeshStore.setState({ byAddr: {} });
  usePairing.setState({ addr: null });
  setHelperSendAsker({ confirm, alert });
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = new URL(url).pathname;
    calls.push(`${init?.method ?? "GET"} ${path}`);
    if (loaderClosed && path === "/api/payload/send")
      return new Response(JSON.stringify({ error: "refused", reason: "loader_closed" }), { status: 502 });
    const body = path === "/api/version" ? { version: "0.0.9" } : path === "/api/ps4/status" ? status : path === "/api/mesh/state" ? mesh : {};
    return new Response(JSON.stringify(body), { status: 200 });
  });
});

const sent = () => calls.includes("POST /api/payload/send");
const send = () => sendHelperTo(A, "PS4", { how: "test" });

describe("sending the helper", () => {
  it("goes straight out when none runs", async () => {
    status = { ok: false };
    expect(await send()).toBe(true);
    expect(sent()).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it("sends nothing when the same one already runs, and says so", async () => {
    status = { ok: true, version: "0.0.9", paired: true };
    expect(await send()).toBe(false);
    expect(alert).toHaveBeenCalledOnce();
    expect(sent()).toBe(false);
  });

  it("replaces an older one without a question", async () => {
    status = { ok: true, version: "0.0.8", paired: true };
    expect(await send()).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it("asks before a downgrade, and No sends nothing", async () => {
    status = { ok: true, version: "0.1.0", paired: true };
    confirmed = false;
    expect(await send()).toBe(false);
    expect(confirm).toHaveBeenCalledOnce();
    expect(sent()).toBe(false);
  });

  it("asks before stopping another device's work, naming it, and tells the others first", async () => {
    status = { ok: true, version: "0.0.8", paired: true };
    mesh = { supported: true, rev: 1, ev: 0, now: 1, you: "me", devices: [{ id: "x", name: "MacBook", online: true, activity: [{ kind: "upload", title: "Game.pkg" }] }] };
    expect(await send()).toBe(true);
    expect(JSON.stringify(confirm.mock.calls[0])).toContain("MacBook: Upload Game.pkg");
    expect(calls.indexOf("POST /api/mesh/announce")).toBeLessThan(calls.indexOf("POST /api/payload/send"));
    expect(calls).toContain("POST /api/mesh/announce");
  });

  it("a helper that has not let this device in: the pairing dialog, never a send", async () => {
    status = { helper_running: true, paired: false, why: "approval" };
    expect(await send()).toBe(false);
    expect(sent()).toBe(false);
    expect(usePairing.getState().addr).toBe(A);
  });

  it("nothing on 9021: the shell shows how to start the loader, also over a running older helper (#188)", async () => {
    status = { ok: true, version: "0.0.8", paired: true };
    loaderClosed = true;
    await expect(send()).rejects.toMatchObject({ reason: "loader_closed" });
    expect(useLoaderHelp.getState().ps4).toEqual({ addr: A, name: "PS4" });
  });

  it("not where the screen shows it itself, nor for a send to 9090", async () => {
    status = { ok: false };
    loaderClosed = true;
    await expect(sendHelperTo(A, "PS4", { how: "test", showsLoaderHelp: true })).rejects.toThrow();
    await expect(sendHelperTo(A, "PS4", { how: "test", port: 9090 })).rejects.toThrow();
    expect(useLoaderHelp.getState().ps4).toBeNull();
  });

  it("without the app's dialogs nothing that needs a question is sent", async () => {
    setHelperSendAsker({ confirm, alert })();
    status = { ok: true, version: "0.1.0", paired: true };
    expect(await send()).toBe(false);
    expect(sent()).toBe(false);
  });
});
