import { describe, expect, it } from "vitest";
import { explainError, explainRemotePlayError } from "../lib/errorText";
import { ENGINE_URL, EngineError } from "./engine";
import {
  remotePlayWsUrl,
  rpChooseUser,
  rpForget,
  rpPairAttempts,
  rpRegister,
  rpSignedIn,
  rpStart,
  rpStatus,
  rpStop,
  rpWake,
  wakeLogin,
  wakeLoginPasscode,
} from "./remotePlay";

/** A fetch that records what it was asked and answers `status` with `body`. */
function answering(status: number, body: string) {
  const calls: { url: string; method?: string; body?: unknown }[] = [];
  const fetchImpl = async (url: string, init?: RequestInit) => {
    calls.push({
      url,
      method: init?.method,
      body: typeof init?.body === "string" ? JSON.parse(init.body) : undefined,
    });
    return new Response(body, { status });
  };
  return { calls, fetchImpl };
}

async function failure(p: Promise<unknown>): Promise<EngineError> {
  const err = await p.then(
    () => undefined,
    (e: unknown) => e,
  );
  expect(err).toBeInstanceOf(EngineError);
  return err as EngineError;
}

describe("remote play API", () => {
  it("reads the status", async () => {
    const { calls, fetchImpl } = answering(200, '{"registered":true,"nickname":"PS4-123","session":"streaming"}');
    await expect(rpStatus("192.168.1.50", { fetchImpl })).resolves.toEqual({
      registered: true,
      users: [],
      autoPair: false,
      nickname: "PS4-123",
      session: "streaming",
      error: null,
      code: null,
      passcode: false,
    });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/rp/status?addr=192.168.1.50`);
  });

  it("reads the paired users, and picks or forgets one", async () => {
    const status = answering(200, '{"registered":true,"users":[{"id":"0a1b2c3d","name":"Alice","chosen":true},{"name":"no id"}]}');
    expect((await rpStatus("ps4", { fetchImpl: status.fetchImpl })).users).toEqual([
      { id: "0a1b2c3d", name: "Alice", chosen: true, accountKnown: false },
    ]);
    const pick = answering(200, '{"ok":true,"users":[]}');
    await rpChooseUser("ps4", "0a1b2c3d", { fetchImpl: pick.fetchImpl });
    expect(pick.calls[0]).toMatchObject({ url: `${ENGINE_URL}/api/ps4/rp/user`, body: { addr: "ps4", user: "0a1b2c3d" } });
    const forget = answering(200, '{"ok":true,"forgotten":true}');
    await rpForget("ps4", "0a1b2c3d", { fetchImpl: forget.fetchImpl });
    expect(forget.calls[0].body).toEqual({ addr: "ps4", user: "0a1b2c3d" });
  });

  it("reads who is using the PS4", async () => {
    const { fetchImpl } = answering(
      200,
      '{"ok":true,"signed_in":true,"user_id":5,"name":"Alice","has_account":true,"paired":"0a1b2c3d","users":[{"user_id":5,"name":"Alice","in_front":true,"has_account":true,"paired":"0a1b2c3d"},{}]}',
    );
    expect(await rpSignedIn("ps4", { fetchImpl })).toEqual({
      signedIn: true,
      userId: 5,
      name: "Alice",
      hasAccount: true,
      paired: "0a1b2c3d",
      users: [{ userId: 5, name: "Alice", inFront: true, hasAccount: true, paired: "0a1b2c3d" }],
    });
  });

  it("reads a passcode ask and why a session ended", async () => {
    const { fetchImpl } = answering(
      200,
      '{"registered":true,"session":"starting","passcode":true,"code":"passcode_cancelled","error":"x"}',
    );
    const s = await rpStatus("ps4", { fetchImpl });
    expect(s.passcode).toBe(true);
    expect(s.code).toBe("passcode_cancelled");
  });

  it("reads the pairing tries", async () => {
    const { calls, fetchImpl } = answering(
      200,
      '{"attempts":[{"at_ms":5,"addr":"ps4","ok":false,"code":"80108b09","reason":"wrong_pin"},{"ok":true},"junk"]}',
    );
    const list = await rpPairAttempts({ fetchImpl });
    expect(calls[0].url).toBe(`${ENGINE_URL}/api/ps4/rp/pair/attempts`);
    expect(list).toEqual([
      { atMs: 5, addr: "ps4", ok: false, code: "80108b09", reason: "wrong_pin" },
      { atMs: 0, addr: "", ok: true, code: null, reason: null },
      { atMs: 0, addr: "", ok: false, code: null, reason: null },
    ]);
  });

  it("an unknown session word is idle", async () => {
    const { fetchImpl } = answering(200, '{"registered":false,"session":"odd","error":"gone"}');
    const s = await rpStatus("ps4", { fetchImpl });
    expect(s).toEqual({ registered: false, users: [], autoPair: false, nickname: null, session: "idle", error: "gone", code: null, passcode: false });
  });

  it("pairs with the PIN", async () => {
    const { calls, fetchImpl } = answering(200, '{"ok":true,"nickname":"PS4-123","mac":"aabbccddeeff"}');
    await expect(rpRegister("192.168.1.50", "1234 5678", { fetchImpl })).resolves.toEqual({
      nickname: "PS4-123",
      mac: "aabbccddeeff",
      userName: "",
    });
    expect(calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/rp/regist`,
      method: "POST",
      body: { addr: "192.168.1.50", pin: "1234 5678" },
    });
  });

  it("a wrong PIN has its own words", async () => {
    const { fetchImpl } = answering(403, '{"error":"The PIN was wrong","reason":"wrong_pin"}');
    const err = await failure(rpRegister("ps4", "11111111", { fetchImpl }));
    expect(err.reason).toBe("wrong_pin");
    expect(explainRemotePlayError(err).key).toBe("rp_err_wrong_pin");
  });

  it("maps the other refusals", () => {
    const e = (reason: string) => new EngineError("http", "x", 409, reason);
    expect(explainRemotePlayError(e("not_answering")).key).toBe("rp_err_not_answering");
    expect(explainRemotePlayError(e("no_account")).key).toBe("rp_err_no_account");
    expect(explainRemotePlayError(e("no_online_id")).key).toBe("rp_err_no_online_id");
    expect(explainRemotePlayError(e("not_registered")).key).toBe("rp_err_not_registered");
    expect(explainRemotePlayError(e("busy")).key).toBe("rp_err_busy");
    expect(explainRemotePlayError(e("refused")).key).toBe("rp_err_refused");
    expect(explainRemotePlayError(e("refused")).details).toContain("refused");
    // Other screens keep their general words for these two.
    expect(explainError(e("busy")).key).toBe("err_busy");
    expect(explainError(e("refused")).key).toBe("err_refused");
    expect(explainRemotePlayError(e("helper_not_running")).key).toBe("err_helper_not_running");
    expect(explainRemotePlayError(new Error("x")).key).toBe("err_request_failed");
  });

  it("starts, stops, wakes and forgets", async () => {
    const start = answering(200, '{"ok":true,"session":"starting","width":1920,"height":1080,"fps":60}');
    await expect(rpStart("ps4", { height: 1080, fps: 60 }, { fetchImpl: start.fetchImpl })).resolves.toEqual({
      width: 1920,
      height: 1080,
      fps: 60,
    });
    expect(start.calls[0].body).toEqual({ addr: "ps4", height: 1080, fps: 60, keyboard: true });

    const stop = answering(200, '{"ok":true,"stopped":true}');
    await expect(rpStop("ps4", { fetchImpl: stop.fetchImpl })).resolves.toBe(true);
    expect(stop.calls[0].url).toBe(`${ENGINE_URL}/api/ps4/rp/stop`);

    const wake = answering(200, '{"ok":true}');
    await rpWake("ps4", { fetchImpl: wake.fetchImpl });
    expect(wake.calls[0]).toMatchObject({ method: "POST", body: { addr: "ps4" } });

    const forget = answering(200, '{"ok":true,"forgotten":false}');
    await expect(rpForget("ps4", undefined, { fetchImpl: forget.fetchImpl })).resolves.toBe(false);
  });

  it("a start without a pairing says so", async () => {
    const { fetchImpl } = answering(409, '{"error":"not paired","reason":"not_registered"}');
    const err = await failure(rpStart("ps4", { height: 720, fps: 30 }, { fetchImpl }));
    expect(err.status).toBe(409);
    expect(explainRemotePlayError(err).key).toBe("rp_err_not_registered");
  });

  it("wakes and signs in, asking for the passcode", async () => {
    const ask = answering(200, '{"state":"passcode","id":"abc","retry":false,"wait_s":180}');
    await expect(wakeLogin("ps4", { fetchImpl: ask.fetchImpl })).resolves.toEqual({
      kind: "passcode",
      id: "abc",
      retry: false,
      waitS: 180,
    });
    expect(ask.calls[0]).toEqual({
      url: `${ENGINE_URL}/api/ps4/power/wake-login`,
      method: "POST",
      body: { addr: "ps4", ask_passcode: true },
    });
    const done = answering(200, '{"ok":true,"signed_in":true}');
    await expect(wakeLoginPasscode("abc", { passcode: "1234" }, { fetchImpl: done.fetchImpl })).resolves.toEqual({
      kind: "done",
      signedIn: true,
      passcodeNeeded: false,
    });
    expect(done.calls[0].body).toEqual({ id: "abc", passcode: "1234" });
    const cancel = answering(502, '{"error":"cancelled","reason":"passcode_cancelled"}');
    const err = await failure(wakeLoginPasscode("abc", { cancel: true }, { fetchImpl: cancel.fetchImpl }));
    expect(err.reason).toBe("passcode_cancelled");
    expect(cancel.calls[0].body).toEqual({ id: "abc", cancel: true });
  });

  it("the WebSocket address follows the engine's", () => {
    expect(remotePlayWsUrl("192.168.1.50")).toBe("ws://127.0.0.1:19310/api/ps4/rp/ws?addr=192.168.1.50");
    expect(remotePlayWsUrl("a b", "https://x:1")).toBe("wss://x:1/api/ps4/rp/ws?addr=a%20b");
  });
});
