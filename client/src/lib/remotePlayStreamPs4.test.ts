import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const rpStart = vi.fn(async (..._a: unknown[]) => ({ width: 1280, height: 720, fps: 60 }));
const rpStop = vi.fn(async (..._a: unknown[]) => true);
const rpStatus = vi.fn(async () => ({ registered: true, nickname: null, session: "idle", error: null, code: "lost", passcode: false }));
vi.mock("../api/remotePlay", () => ({
  rpStart: (...a: unknown[]) => rpStart(...a),
  rpStop: (...a: unknown[]) => rpStop(...a),
  rpStatus: () => rpStatus(),
  isFriendsPlaying: () => false,
  remotePlayWsUrl: (addr: string) => `ws://engine/api/ps4/rp/ws?addr=${addr}`,
}));

import { EngineError } from "../api/engine";
import { fromWire, RemotePlayStream, type StreamError } from "./remotePlayStream";

class Socket {
  static readonly OPEN = 1;
  readyState = 1;
  binaryType = "";
  sent: unknown[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(readonly url: string) {
    sockets.push(this);
  }
  send(m: unknown) {
    this.sent.push(m);
  }
  close() {
    this.onclose?.();
  }
  say(v: unknown) {
    this.onmessage?.({ data: JSON.stringify(v) });
  }
}
let sockets: Socket[] = [];

beforeEach(() => {
  sockets = [];
  rpStart.mockClear();
  rpStop.mockClear();
  const events = new EventTarget();
  vi.stubGlobal("window", {
    addEventListener: events.addEventListener.bind(events),
    removeEventListener: events.removeEventListener.bind(events),
    setTimeout,
    clearTimeout,
    setInterval: () => 0,
    clearInterval,
    requestAnimationFrame: () => 0,
    cancelAnimationFrame: () => {},
  });
  vi.stubGlobal("document", {
    createElement: () => ({
      dataset: {},
      style: { setProperty() {}, cssText: "" },
      addEventListener() {},
      getContext: () => null,
      ownerDocument: { defaultView: null },
    }),
    addEventListener() {},
    removeEventListener() {},
    visibilityState: "visible",
  });
  vi.stubGlobal("WebSocket", Socket);
  vi.stubGlobal("VideoDecoder", { isConfigSupported: async () => ({ supported: true }) });
});
afterEach(() => vi.unstubAllGlobals());

const flush = () => new Promise((r) => setTimeout(r, 5));

function stream(opts: { attach?: boolean; user?: string } = {}) {
  const phases: string[] = [];
  const errors: StreamError[] = [];
  const s = new RemotePlayStream({
    host: "192.168.1.50",
    width: 1280,
    height: 720,
    fps: 60,
    bitrateKbps: 6000,
    lowLatency: true,
    // No sound or picture here: only the session is looked at.
    pictureHere: false,
    ...opts,
    onPhase: (p) => phases.push(p),
    onStats: () => {},
    onError: (e) => errors.push(e),
    readPad: () => ({ buttons: 0, l2: 0, r2: 0, lx: 0, ly: 0, rx: 0, ry: 0 }),
  });
  return { s, phases, errors };
}

describe("the engine's records", () => {
  const record = (kind: number, payload: number[]) => Uint8Array.from([kind, 1, 0, 0, 0, 1, 0, 0, 0, 2, ...payload]).buffer;

  it("become a kind and its payload, with the time apart", () => {
    const r = fromWire(record(1, [7, 8, 9]), () => 0)!;
    expect(r.kind).toBe(1);
    expect([...new Uint8Array(r.whole)]).toEqual([1, 7, 8, 9]);
    expect(r.micros).toBe(2 ** 32 + 2);
  });

  it("give each sound packet its place in the order", () => {
    let n = 0x0103;
    const r = fromWire(record(4, [0xaa]), () => n++)!;
    expect([...new Uint8Array(r.whole)]).toEqual([4, 1, 3, 0xaa]);
  });

  it("are left out when they are too short", () => {
    expect(fromWire(new ArrayBuffer(9), () => 0)).toBeNull();
  });
});

describe("a session with a PS4", () => {
  it("is asked for first, then joined", async () => {
    const { s, phases } = stream();
    await s.start();
    expect(rpStart).toHaveBeenCalledWith("192.168.1.50", { height: 720, fps: 60 }, expect.objectContaining({ bitrateKbps: 6000, lowLatency: true }));
    expect(sockets[0].url).toContain("addr=192.168.1.50");
    sockets[0].onopen?.();
    sockets[0].say({ stage: "waking" });
    sockets[0].say({ stage: "starting" });
    sockets[0].say({ stage: "streaming" });
    expect(phases).toEqual(["connecting", "waking", "starting", "playing"]);
  });

  it("is only joined when it runs already", async () => {
    const { s } = stream({ attach: true });
    await s.start();
    expect(rpStart).not.toHaveBeenCalled();
    expect(sockets).toHaveLength(1);
  });

  it("says why it was refused, and opens nothing", async () => {
    rpStart.mockRejectedValueOnce(new EngineError("http", "A session is already running.", 409, "busy"));
    const { s, phases, errors } = stream();
    await s.start();
    expect(errors).toMatchObject([{ code: "start", detail: "A session is already running." }]);
    expect(sockets).toHaveLength(0);
    expect(phases[phases.length - 1]).toBe("ended");
  });

  it("stopped while it was starting is stopped once it is up", async () => {
    let up: (v: { width: number; height: number; fps: number }) => void = () => {};
    rpStart.mockImplementationOnce(() => new Promise((r) => (up = r)));
    const { s, phases } = stream();
    const started = s.start();
    await flush();
    s.stop();
    up({ width: 1280, height: 720, fps: 60 });
    await started;
    expect(rpStop).toHaveBeenCalled();
    expect(sockets).toHaveLength(0);
    expect(phases[phases.length - 1]).toBe("ended");
  });

  it("that ends with an error asks the engine what it was, then says so", async () => {
    const { s, phases, errors } = stream();
    await s.start();
    const ws = sockets[0];
    ws.onopen?.();
    ws.say({ stage: "streaming" });
    ws.say({ stage: "idle", error: "The PS4 stopped sending" });
    ws.close();
    await flush();
    expect(errors).toEqual([{ code: "lost", detail: "The PS4 stopped sending" }]);
    expect(phases[phases.length - 1]).toBe("ended");
  });

  it("ended by the console says the console's words", async () => {
    const { s, errors } = stream();
    await s.start();
    sockets[0].onopen?.();
    sockets[0].say({ stage: "streaming" });
    sockets[0].say({ stage: "idle", error: "The PS4 ended the session: Server shutting down", code: "other" });
    expect(errors).toEqual([{ code: "console_ended", detail: "Server shutting down" }]);
  });

  it("ended by its own user at the PS4 says so", async () => {
    const { s, errors } = stream();
    await s.start();
    sockets[0].onopen?.();
    sockets[0].say({ stage: "streaming" });
    sockets[0].say({ stage: "idle", error: "The PS4 ended the session: Server shutting down", code: "other", reason: "Server shutting down", same_user: "picked" });
    expect(errors).toEqual([{ code: "console_ended", detail: "Server shutting down", sameUser: "picked" }]);
  });

  it("the PS4 is not ready for says why, and when to try again", async () => {
    const { s, errors } = stream();
    await s.start();
    sockets[0].onopen?.();
    sockets[0].say({ stage: "idle", error: "session init closed", code: "busy", retry_s: 12 });
    expect(errors).toEqual([{ code: "busy", detail: "session init closed", retryS: 12 }]);
  });

  it("plays as the user it was started for", async () => {
    const { s } = stream({ user: "0a1b2c3d" });
    await s.start();
    expect(rpStart).toHaveBeenCalledWith("192.168.1.50", { height: 720, fps: 60 }, expect.objectContaining({ user: "0a1b2c3d" }));
  });

  it("gone while this page was away is said; one that just ended is not", async () => {
    const away = stream({ attach: true });
    await away.s.start();
    sockets[0].onopen?.();
    sockets[0].say({ stage: "idle" });
    expect(away.errors).toEqual([{ code: "no_session", detail: "" }]);
    const here = stream();
    await here.s.start();
    sockets[1].onopen?.();
    sockets[1].say({ stage: "streaming" });
    sockets[1].say({ stage: "idle" });
    expect(here.errors).toEqual([]);
  });
});
