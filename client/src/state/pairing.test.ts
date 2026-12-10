import { beforeEach, describe, expect, it, vi } from "vitest";
import { usePairing } from "./pairing";

const A = "192.0.2.10";
const B = "192.0.2.11";
let status: Record<string, unknown> = {};
let pair: { status: number; body: unknown };
const noWait = async () => undefined;

beforeEach(() => {
  pair = { status: 200, body: {} };
  usePairing.setState({ addr: null, why: null, busy: false, error: null, quiet: {}, codeless: false });
  vi.stubGlobal("fetch", async (url: string) =>
    new URL(url).pathname === "/api/ps4/pair"
      ? new Response(JSON.stringify(pair.body), { status: pair.status })
      : new Response(JSON.stringify(status), { status: 200 }),
  );
});

const waits = (why: string) => ({ helper_running: true, paired: false, why });
const p = () => usePairing.getState();

describe("being let in", () => {
  it("tells the four cases apart", async () => {
    for (const why of ["code", "closed", "approval", "blocked"]) {
      status = waits(why);
      await p().openFor(A);
      expect(p()).toMatchObject({ addr: A, why, busy: false });
    }
  });

  it("closes once this device is in", async () => {
    status = waits("approval");
    await p().openFor(A);
    let asked = 0;
    await p().wait(5, 0, async () => {
      if (++asked === 2) status = { ok: true, paired: true };
    });
    expect(p().addr).toBeNull();
    expect(asked).toBeLessThanOrEqual(3);
  });

  it("stops waiting when the answer changes", async () => {
    status = waits("approval");
    await p().openFor(A);
    status = waits("blocked");
    await p().wait(5, 0, noWait);
    expect(p()).toMatchObject({ addr: A, why: "blocked" });
  });

  it("a wrong code keeps asking and says so; the right one closes it", async () => {
    status = waits("code");
    await p().openFor(A);
    pair = { status: 403, body: { error: "not the code", reason: "not_paired" } };
    await p().confirm("111111");
    expect(p().why).toBe("code");
    expect(p().error).toBeTruthy();
    pair = { status: 200, body: { ok: true } };
    status = { ok: true, paired: true };
    await p().confirm("123456");
    expect(p().addr).toBeNull();
  });

  it("no code on the TV keeps the explanation on show", async () => {
    status = waits("code");
    await p().openFor(A);
    p().noCode();
    await p().wait(2, 0, noWait);
    expect(p().why).toBe("closed");
    await p().retry();
    expect(p().why).toBe("code");
  });

  it("opens by itself once: not again after it was closed", async () => {
    status = waits("closed");
    p().openByItself(A);
    expect(p().addr).toBe(A);
    p().dismiss();
    p().openByItself(A);
    expect(p().addr).toBeNull();
    p().openByItself(B);
    expect(p().addr).toBe(B);
  });
});
