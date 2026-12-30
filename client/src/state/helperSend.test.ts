import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { usePayloadsStore } from "../lib/payloads";
import { useActivity } from "./activity";
import { useConsoleStatusStore } from "./consoleStatus";
import { useDiscoverStore } from "./discover";
import { ANSWER_MS, clearHelperSend, sendHelperTo, setHelperSendAsker, useHelperSends, useLoaderHelp } from "./helperSend";
import { useMeshStore } from "./mesh";
import { usePairing } from "./pairing";

const A = "192.0.2.10";
let calls: string[] = [];
let status: unknown;
let mesh: unknown;
let confirmed = true;
let loaderClosed = false;
/** GoldHEN's port takes the ELF loader, which then runs. */
let goldhenOpens = true;
/** Which form of the ELF loader GoldHEN starts: an older one starts raw code only. */
let starts: "both" | "elf" | "raw" | "none" = "both";
/** GoldHEN's port stops answering after it took this many sends. */
let diesAfter = Infinity;
/** The form of each ELF loader GoldHEN's port took, in order. */
let forms: string[] = [];
let cooldown = false;
/** Where each send went, in order. */
let ports: string[] = [];
const LOADER = { id: "elfldr", name: "elfldr", current: { tag: "v0.7", file: "elfldr.elf", path: "/kept/elfldr.elf", size: 1, downloaded_at: 1 }, versions: [] };
const confirm = vi.fn(async (o: { title: string }) => (void o, confirmed));
const alert = vi.fn(async () => undefined);

beforeEach(() => {
  calls = [];
  confirmed = true;
  loaderClosed = false;
  goldhenOpens = true;
  starts = "both";
  diesAfter = Infinity;
  forms = [];
  cooldown = false;
  ports = [];
  mesh = {};
  useLoaderHelp.setState({ ps4: null });
  useHelperSends.setState({ byAddr: {} });
  usePayloadsStore.setState({ ports: {}, helperPorts: {}, said: {} });
  useDiscoverStore.setState({ found: [{ addr: A, firmware: "9.00" }], error: null });
  confirm.mockClear();
  alert.mockClear();
  useMeshStore.setState({ byAddr: {} });
  usePairing.setState({ addr: null });
  setHelperSendAsker({ confirm, alert });
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    const path = new URL(url).pathname;
    calls.push(`${init?.method ?? "GET"} ${path}`);
    if (path === "/api/payload/send") ports.push(new URL(url).searchParams.get("port") ?? "");
    if (path === "/api/ps4/payloads/send") {
      const body = JSON.parse(String(init?.body)) as { port: number; raw?: boolean };
      ports.push(String(body.port));
      if (!goldhenOpens || forms.length >= diesAfter) return new Response(JSON.stringify({ error: "refused", reason: "loader_closed" }), { status: 502 });
      const form = body.raw ? "raw" : "elf";
      forms.push(form);
      if (starts === "both" || starts === form) loaderClosed = false;
    }
    if (path === "/api/payloads/sources") return new Response(JSON.stringify({ sources: [LOADER] }), { status: 200 });
    if (cooldown && path === "/api/payload/send")
      return new Response(JSON.stringify({ error: "wait", reason: "cooldown", retry_after_s: 40 }), { status: 429 });
    if (loaderClosed && path === "/api/payload/send")
      return new Response(JSON.stringify({ error: "refused", reason: "loader_closed" }), { status: 502 });
    if (status === "away" && path === "/api/ps4/status")
      return new Response(JSON.stringify({ error: "no answer", reason: "unreachable" }), { status: 502 });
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
    expect(confirm.mock.calls[0][0]).toMatchObject({ details: [`PS4 (${A})`] });
    expect(sent()).toBe(false);
  });

  it("asks before stopping another device's work, naming it, and tells the others first", async () => {
    status = { ok: true, version: "0.0.8", paired: true };
    mesh = { supported: true, rev: 1, ev: 0, now: 1, you: "me", devices: [{ id: "x", name: "MacBook", online: true, activity: [{ kind: "upload", title: "Game.pkg" }] }] };
    expect(await send()).toBe(true);
    expect(JSON.stringify(confirm.mock.calls[0])).toContain("MacBook: Upload Game.pkg");
    // And which PS4: the question comes seconds after the press, maybe with another one on show.
    expect(confirm.mock.calls[0][0]).toMatchObject({ details: [`PS4 (${A})`] });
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

describe("how a send goes, for every place that shows it", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    status = { ok: false };
  });
  afterEach(() => vi.useRealTimers());
  const view = () => useHelperSends.getState().byAddr[A];
  /** `ms`: the ELF loader gets a few seconds to start, each time it is sent. */
  const run = async (o: { how: string; showsLoaderHelp?: boolean } = { how: "test", showsLoaderHelp: true }, ms = 8000) => {
    const p = sendHelperTo(A, "PS4", o).then(
      (v) => v,
      () => "failed",
    );
    await vi.advanceTimersByTimeAsync(ms);
    return p;
  };
  const TWICE = 16000;

  it("waits for the helper to answer, and says when it does", async () => {
    expect(await run()).toBe(true);
    expect(view()).toEqual({ kind: "busy", step: "start" });
    // Pressed again meanwhile, here or elsewhere: one send, not two.
    expect(await sendHelperTo(A, "PS4", { how: "again" })).toBe(false);
    expect(ports).toEqual(["9021"]);
    status = { ok: true, version: "0.0.9", paired: true };
    await vi.advanceTimersByTimeAsync(3000);
    expect(view()).toEqual({ kind: "up" });
    await vi.advanceTimersByTimeAsync(6000);
    expect(view()).toBeUndefined();
  });

  it("the shell's own look finds it first: no second wait", async () => {
    const p = send();
    await vi.advanceTimersByTimeAsync(500);
    expect(await p).toBe(true);
    expect(view()).toEqual({ kind: "busy", step: "start" });
    const up = { helperUp: true, helperVersion: "0.0.9", paired: true } as never;
    // Another PS4's light says nothing about this one.
    useConsoleStatusStore.getState().set("192.0.2.99", { light: "up", status: up, at: Date.now() });
    await vi.advanceTimersByTimeAsync(10);
    expect(view()).toEqual({ kind: "busy", step: "start" });
    useConsoleStatusStore.getState().set(A, { light: "up", status: up, at: Date.now() });
    await vi.advanceTimersByTimeAsync(10);
    expect(view()).toEqual({ kind: "up" });
  });

  it("a helper that never answers is said so, instead of nothing", async () => {
    await run();
    await vi.advanceTimersByTimeAsync(ANSWER_MS);
    expect(view()).toEqual({ kind: "silent" });
    clearHelperSend(A);
    expect(view()).toBeUndefined();
  });

  it("an older helper that goes on answering is not the new one", async () => {
    status = { ok: true, version: "0.0.8", paired: true };
    await run();
    await vi.advanceTimersByTimeAsync(6000);
    expect(view()).toEqual({ kind: "busy", step: "start" });
    status = { ok: true, version: "0.0.9", paired: true };
    await vi.advanceTimersByTimeAsync(3000);
    expect(view()).toEqual({ kind: "up" });
  });

  it("with GoldHEN said, one press starts the ELF loader too", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen" });
    loaderClosed = true;
    expect(await run()).toBe(true);
    expect(ports).toEqual(["9021", "9090", "9021"]);
    expect(useLoaderHelp.getState().ps4).toBeNull();
  });

  it("the message that pops up is in the app's words, not the loader's", async () => {
    loaderClosed = true;
    await run();
    const last = useActivity.getState().entries.find((e) => e.kind === "helper");
    expect(last?.outcome).toBe("failed");
    expect(last?.error).toContain("Nothing answered on the PS4's loader port");
  });

  it("not said: nothing goes to GoldHEN's port", async () => {
    loaderClosed = true;
    expect(await run()).toBe("failed");
    expect(ports).toEqual(["9021"]);
    expect(view()).toEqual({ kind: "closed", port: 9021 });
  });

  it("the ELF loader is already there: only the helper goes", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen" });
    expect(await run()).toBe(true);
    expect(ports).toEqual(["9021"]);
  });

  it("GoldHEN's port is closed too: said, and tried once", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen" });
    loaderClosed = true;
    goldhenOpens = false;
    expect(await run()).toBe("failed");
    expect(ports).toEqual(["9021", "9090"]);
    expect(view()).toMatchObject({ kind: "closed", port: 9021, why: expect.stringContaining("port 9090 either") });
  });

  it("an older GoldHEN takes the ELF and never starts it: the loader goes once more as raw code, and that way first from then on", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen" });
    loaderClosed = true;
    starts = "raw";
    expect(await run(undefined, TWICE)).toBe(true);
    expect(forms).toEqual(["elf", "raw"]);
    expect(ports).toEqual(["9021", "9090", "9021", "9090", "9021"]);
    expect(usePayloadsStore.getState().said[A]).toEqual({ runs: "goldhen", form: "raw" });
    expect(useLoaderHelp.getState().ps4).toBeNull();

    // After the PS4's next start: raw code at once, and no ELF before it.
    useHelperSends.setState({ byAddr: {} });
    loaderClosed = true;
    forms = [];
    ports = [];
    expect(await run()).toBe(true);
    expect(forms).toEqual(["raw"]);
    expect(ports).toEqual(["9021", "9090", "9021"]);
  });

  it("raw code went first and did not open the port: the ELF goes, and is first again", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen", form: "raw" });
    loaderClosed = true;
    starts = "elf";
    expect(await run(undefined, TWICE)).toBe(true);
    expect(forms).toEqual(["raw", "elf"]);
    expect(usePayloadsStore.getState().said[A]).toEqual({ runs: "goldhen" });
  });

  it("neither form opens port 9021: each went once, and it says so", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen" });
    loaderClosed = true;
    starts = "none";
    expect(await run(undefined, TWICE)).toBe("failed");
    expect(forms).toEqual(["elf", "raw"]);
    expect(ports).toEqual(["9021", "9090", "9021", "9090", "9021"]);
    expect(view()).toMatchObject({ kind: "closed", port: 9021, why: expect.stringContaining("as an .elf and as a .bin file") });
    expect(view()).toMatchObject({ why: expect.stringContaining("older than 2.4b18.10") });
    // Nothing was learned about this PS4.
    expect(usePayloadsStore.getState().said[A]).toEqual({ runs: "goldhen" });
  });

  it("GoldHEN's port is gone after it took the ELF: said, and raw code goes first after the PS4's restart", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen" });
    loaderClosed = true;
    starts = "none";
    diesAfter = 1;
    expect(await run(undefined, TWICE)).toBe("failed");
    expect(forms).toEqual(["elf"]);
    expect(ports).toEqual(["9021", "9090", "9021", "9090"]);
    expect(view()).toMatchObject({ kind: "closed", port: 9021, why: expect.stringContaining("then stopped answering") });
    expect(usePayloadsStore.getState().said[A]).toEqual({ runs: "goldhen", form: "raw" });
  });

  it("pressed on the card, and GoldHEN's port is gone after the ELF: the next press sends raw code by itself", async () => {
    loaderClosed = true;
    starts = "raw";
    diesAfter = 1;
    const p = sendHelperTo(A, "PS4", { how: "card", showsLoaderHelp: true, startLoader: { kind: "newest", atLeast: "v0.7" } }).then(
      (v) => v,
      () => "failed",
    );
    await vi.advanceTimersByTimeAsync(TWICE);
    expect(await p).toBe("failed");
    expect(forms).toEqual(["elf"]);
    expect(usePayloadsStore.getState().said[A]).toEqual({ runs: "goldhen", form: "raw" });
    // The PS4 was restarted and GoldHEN loaded again: its port is back.
    diesAfter = Infinity;
    forms = [];
    ports = [];
    useHelperSends.setState({ byAddr: {} });
    expect(await run()).toBe(true);
    expect(forms).toEqual(["raw"]);
    expect(ports).toEqual(["9021", "9090", "9021"]);
  });

  it("starting it once through GoldHEN is remembered for the next press", async () => {
    loaderClosed = true;
    const p = sendHelperTo(A, "PS4", { how: "card", showsLoaderHelp: true, startLoader: { kind: "newest", atLeast: "v0.7" } });
    await vi.advanceTimersByTimeAsync(8000);
    expect(await p).toBe(true);
    expect(ports).toEqual(["9090", "9021"]);
    expect(usePayloadsStore.getState().said[A]).toEqual({ runs: "goldhen" });
  });

  it("a PS4 that does not answer at all is not one without a loader", async () => {
    usePayloadsStore.getState().say(A, { runs: "goldhen" });
    status = "away";
    loaderClosed = true;
    expect(await run()).toBe("failed");
    expect(ports).toEqual(["9021"]);
    expect(view()).toEqual({ kind: "away" });
    expect(useLoaderHelp.getState().ps4).toBeNull();
  });

  it("a port of one's own that is closed says which one", async () => {
    usePayloadsStore.setState({ helperPorts: { [A]: 9100 } });
    loaderClosed = true;
    expect(await run({ how: "test" })).toBe("failed");
    expect(view()).toEqual({ kind: "closed", port: 9100 });
    expect(useLoaderHelp.getState().ps4).toBeNull();
  });

  it("sent moments ago: it says when it can go again, and nothing is sent then", async () => {
    cooldown = true;
    const at = Date.now();
    expect(await run()).toBe("failed");
    expect(view()).toEqual({ kind: "held", until: at + 40_000 });
    await vi.advanceTimersByTimeAsync(60_000);
    expect(ports).toEqual(["9021"]);
  });
});
