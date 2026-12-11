import { afterEach, describe, expect, it, vi } from "vitest";

const rpStop = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock("../../api/remotePlay", async (real) => ({ ...(await real<typeof import("../../api/remotePlay")>()), rpStop }));

import { cameraRefused, okToJoin, resolveCode } from "./JoinAFriend";
import type { FindAnswer } from "../../lib/room/roomCode";
import { useRpLive, type LiveStream } from "../../state/rpLive";
import { useToasts } from "../../state/toasts";
import type { JoinLink } from "../../lib/joinProtocol";

describe("okToJoin with Remote Play running", () => {
  const tr = (_k: string, _v: unknown, fallback?: string) => fallback ?? _k;
  const link = { origin: "http://192.168.1.20:19310", name: "Sam" } as unknown as JoinLink;
  const close = vi.fn();
  const streaming = () =>
    useRpLive.setState({ live: { addr: "10.0.0.2", stream: { close }, canvas: { remove: () => {} } } as unknown as LiveStream });
  afterEach(() => {
    useRpLive.setState({ live: null });
    rpStop.mockReset();
    close.mockReset();
    useToasts.getState().dismissAll();
  });

  it("goes ahead once the stream has stopped", async () => {
    streaming();
    await expect(okToJoin(tr as never, async () => true, link)).resolves.toBe(true);
    expect(rpStop).toHaveBeenCalledWith("10.0.0.2");
    expect(close).toHaveBeenCalled();
    expect(useRpLive.getState().live).toBeNull();
  });

  it("does not join when the stream doesn't stop, and says so", async () => {
    streaming();
    rpStop.mockRejectedValueOnce(new Error("no answer"));
    await expect(okToJoin(tr as never, async () => true, link)).resolves.toBe(false);
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(["Remote Play is still stopping. Try again in a moment."]);
    expect(useRpLive.getState().live).not.toBeNull();
  });

  it("a No leaves everything as it is", async () => {
    streaming();
    await expect(okToJoin(tr as never, async () => false, link)).resolves.toBe(false);
    expect(rpStop).not.toHaveBeenCalled();
  });
});

describe("cameraRefused", () => {
  it("is a refused permission for getUserMedia's permission errors", () => {
    expect(cameraRefused(new DOMException("denied", "NotAllowedError"))).toBe(true);
    expect(cameraRefused(new DOMException("insecure", "SecurityError"))).toBe(true);
    expect(cameraRefused({ name: "PermissionDeniedError" })).toBe(true);
  });

  it("is not for a missing or busy camera, or anything else", () => {
    expect(cameraRefused(new DOMException("none", "NotFoundError"))).toBe(false);
    expect(cameraRefused(new DOMException("busy", "NotReadableError"))).toBe(false);
    expect(cameraRefused(new Error("boom"))).toBe(false);
    expect(cameraRefused(null)).toBe(false);
    expect(cameraRefused(undefined)).toBe(false);
  });
});

describe("a typed code (resolveCode)", () => {
  const hub = { base: "https://hub.example", viaEngine: false };
  const answer = (a: FindAnswer) => vi.fn(async () => a);

  it("takes a host playing nearby first, without asking the hub", async () => {
    const near = [{ device: {} as never, join: { ws: "ws://192.168.1.20:19310/api/join/ws", host_name: "Sam", code: "K7P2Q9" } as never }];
    const find = answer({ kind: "none" });
    const r = await resolveCode("k7p-2q9", near, hub, "hub.example", find);
    expect(r).toMatchObject({ link: { origin: "http://192.168.1.20:19310", code: "K7P2Q9" }, pw: false });
    expect(find).not.toHaveBeenCalled();
  });

  it("joins the room the hub finds, with the code for the knock", async () => {
    const find = answer({
      kind: "found",
      room: { lobby: "AbCdEfGhIjKlMnOpQr", pk: "PK", pw: true, listed: false, locked: false, inRoom: 1, size: 4, proto: 2, game: null, viewersIn: 0, viewersMax: 0, lid: null },
    });
    const r = await resolveCode("ABC-DEF", [], hub, "hub.example", find);
    expect(find).toHaveBeenCalledWith(hub, "ABCDEF");
    expect(r).toEqual({
      link: { origin: "", invite: null, name: null, room: { lobby: "AbCdEfGhIjKlMnOpQr", hub: "hub.example", via: "rooms", pk: "PK", password: null, code: "ABCDEF" } },
      pw: true,
    });
  });

  it("says why not: no room, too many tries, or today's words for an older hub or none", async () => {
    expect(await resolveCode("ABCDEF", [], hub, "h", answer({ kind: "none" }))).toEqual({ miss: "none" });
    expect(await resolveCode("ABCDEF", [], hub, "h", answer({ kind: "busy", retryS: 60 }))).toEqual({ miss: "busy" });
    expect(await resolveCode("ABCDEF", [], hub, "h", answer({ kind: "old_hub" }))).toEqual({ miss: "code" });
    expect(await resolveCode("ABCDEF", [], hub, "h", answer({ kind: "unreachable" }))).toEqual({ miss: "code" });
    // No hub known yet, or not a code the hub could have (an old-style code with a 0): not asked.
    const find = answer({ kind: "none" });
    expect(await resolveCode("ABCDEF", [], null, "h", find)).toEqual({ miss: "code" });
    expect(await resolveCode("ABCDE0", [], hub, "h", find)).toEqual({ miss: "code" });
    expect(find).not.toHaveBeenCalled();
  });
});
