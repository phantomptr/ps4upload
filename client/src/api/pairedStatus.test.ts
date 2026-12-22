import { describe, expect, it } from "vitest";
import { discoverConsoles, getConsoleStatus } from "./engine";

const answering = (status: number, body: unknown) => async () => new Response(JSON.stringify(body), { status });
const ask = (status: number, body: unknown) => getConsoleStatus("192.0.2.1", { fetchImpl: answering(status, body) });

describe("a helper that has not let this device in", () => {
  it("is read from the engine's own answer", async () => {
    for (const why of ["code", "closed", "approval", "blocked"] as const) {
      expect(await ask(200, { ok: false, helper_running: true, paired: false, why, version: "0.0.9" })).toMatchObject({
        helperUp: true,
        paired: false,
        why,
        helperVersion: "0.0.9",
      });
    }
  });

  it("is read from an older engine's refusal, by what it says", async () => {
    expect(await ask(403, { error: "This PS4 has not accepted this computer yet. Send the helper from this app, which pairs it, or pair with the code the PS4 shows.", reason: "not_paired" })).toMatchObject({ helperUp: true, paired: false, why: "code" });
    expect(await ask(403, { error: "This PS4 has not accepted this computer yet.", reason: "not_paired" })).toMatchObject({ helperUp: true, paired: false, why: "closed" });
    expect(await ask(403, { error: "no", reason: "not_paired", why: "blocked" })).toMatchObject({ why: "blocked" });
  });

  it("is not confused with one that does not run", async () => {
    expect(await ask(502, { error: "x", reason: "helper_not_running" })).toMatchObject({ helperUp: false });
    expect(await ask(200, { ok: false, helper_running: false, paired: false })).toMatchObject({ helperUp: false });
    await expect(ask(502, { error: "x", reason: "unreachable" })).rejects.toThrow();
  });
});

describe("what a restart would stop", () => {
  it("is read when the helper says", async () => {
    expect((await ask(200, { ok: true, paired: true, busy: { uploads: 2, install: 1 } })).busy).toEqual({ uploads: 2, install: true, extract: false, saves: 0, idle: false });
    expect((await ask(200, { ok: true, paired: true, busy: { uploads: 0, saves: 1 } })).busy).toEqual({ uploads: 0, install: false, extract: false, saves: 1, idle: false });
    expect((await ask(200, { ok: true, paired: true, busy: { uploads: 0 } })).busy?.idle).toBe(true);
    expect((await ask(200, { ok: true, paired: true })).busy).toBeUndefined();
  });
});

describe("a PS4 found on the network", () => {
  it("says whether its helper runs, when the engine looked", async () => {
    const found = await discoverConsoles({
      fetchImpl: answering(200, { consoles: [{ addr: "192.0.2.1", helper_running: true }, { addr: "192.0.2.2", helper_running: false }, { addr: "192.0.2.3" }] }),
    });
    expect(found.map((f) => f.helperRunning)).toEqual([true, false, undefined]);
  });
});
