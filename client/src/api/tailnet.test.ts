import { afterEach, describe, expect, it, vi } from "vitest";
import { useConsolesStore } from "../state/consoles";
import { consoleOnTailnet, viaText } from "../state/tailnet";
import { deviceKind, deviceStatus, orderDevices } from "../components/tailscale/TailnetDevices";
import { addOnTailscale } from "../components/tailscale/FoundOnTailscale";
import {
  allowList,
  appTailnetOp,
  bareHost,
  expiryDays,
  parseExtraEndpoints,
  parseExtraPorts,
  shouldAskSystemChoice,
  tailnetOp,
  tailnetProblems,
  tailnetStatus,
  TailnetUnsupportedError,
  TAILNET_SLOW_MS,
  toggleAllowed,
  toOffer,
  type AppTailnetStatus,
  type FoundConsole,
} from "./tailnet";

function answer(status: number, body: unknown) {
  return vi.fn(async (_url: string, _init?: RequestInit) => new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } }));
}
const sent = (f: ReturnType<typeof answer>, i = 0) => JSON.parse(String(f.mock.calls[i][1]?.body)) as Record<string, unknown>;

afterEach(() => vi.unstubAllGlobals());

const base: AppTailnetStatus = {
  ok: true,
  enabled: false,
  state: "off",
  login_url: "",
  ip: "",
  name: "",
  control_url: "",
  hostname: "",
  home_derp: 0,
  derp_connected: false,
  home_latency_ms: -1,
  key_expiry: 0,
  error: "",
  peers: [],
  consoles: [],
};
const tr = (key: string, vars?: Record<string, string | number>) => (vars ? `${key} ${JSON.stringify(vars)}` : key);

describe("the calls", () => {
  it("send what was asked, about the console's own address", async () => {
    const f = answer(200, { ok: true });
    vi.stubGlobal("fetch", f);
    await tailnetOp("192.0.2.9:9130", "allow", { allow_mode: "listed", allow: "100.64.0.5" });
    expect(sent(f)).toEqual({ addr: "192.0.2.9", op: "allow", allow_mode: "listed", allow: "100.64.0.5" });
    await appTailnetOp("test_path", { host: "192.0.2.9", secs: 120 });
    expect(sent(f, 1)).toEqual({ op: "test_path", host: "192.0.2.9", secs: 120 });
    expect(bareHost("ps4.local")).toBe("ps4.local");
  });

  it("tell a helper without Tailscale from a failure", async () => {
    vi.stubGlobal("fetch", answer(501, { error: "x", reason: "unsupported" }));
    await expect(tailnetStatus("192.0.2.9")).rejects.toBeInstanceOf(TailnetUnsupportedError);
    vi.stubGlobal("fetch", answer(502, { error: "x", reason: "unreachable" }));
    await expect(tailnetStatus("192.0.2.9")).rejects.not.toBeInstanceOf(TailnetUnsupportedError);
  });
});

describe("how a PS4 is reached", () => {
  const st = (via: string, latency_ms = -1): AppTailnetStatus => ({
    ...base,
    consoles: [{ host: "192.0.2.9", ip: "100.64.0.9", name: "den", via, latency_ms }],
  });
  it("says nothing at home, and which way it goes away from it", () => {
    expect(viaText(tr, consoleOnTailnet(st("lan"), "192.0.2.9"))).toBe("");
    expect(viaText(tr, consoleOnTailnet(st("direct", 12.4), "192.0.2.9"))).toBe('tn_via_direct {"ms":12}');
    expect(viaText(tr, consoleOnTailnet(st("relayed"), "192.0.2.9"))).toBe("tn_via_relayed");
    expect(viaText(tr, consoleOnTailnet(st("system"), "192.0.2.9"))).toBe("tn_via_system");
    expect(consoleOnTailnet(st("direct"), "192.0.2.10")).toBeNull();
    expect(consoleOnTailnet(null, "192.0.2.9")).toBeNull();
  });
});

describe("PS4s found on Tailscale", () => {
  const found = (over: Partial<FoundConsole>): FoundConsole => ({
    name: "den",
    tailnet_name: "den-ps4u",
    tailnet_ip: "100.64.0.9",
    lan_host: null,
    reachable: true,
    kind: "ps4",
    ...over,
  });
  it("offers a PS4 once, under neither of its addresses, and never a phone", () => {
    expect(toOffer([found({})], [])).toHaveLength(1);
    expect(toOffer([found({})], ["100.64.0.9"])).toHaveLength(0);
    expect(toOffer([found({ lan_host: "192.0.2.9" })], ["192.0.2.9"])).toHaveLength(0);
    expect(toOffer([found({ kind: "device" }), found({ kind: "unknown" })], [])).toHaveLength(0);
  });
  it("goes on the list at its home address when one is known", async () => {
    vi.stubGlobal("fetch", answer(200, base));
    await addOnTailscale("100.64.0.9", "192.0.2.9", "den-ps4u.tail1.ts.net.");
    expect(useConsolesStore.getState().consoles).toEqual([{ addr: "192.0.2.9", name: "den" }]);
  });
});

describe("the devices", () => {
  it("are told apart by name, and a known PS4 by its address", () => {
    expect(deviceKind("den-ps4-ps4u")).toBe("ps4");
    expect(deviceKind("pixel-9-ps4u")).toBe("phone");
    expect(deviceKind("my-ps4-pixel-ps4u")).toBe("phone");
    expect(deviceKind("laptop-ps4u")).toBe("computer");
    const rows = orderDevices(
      [
        { name: "laptop-ps4u", ip: "100.64.0.3", online: true, path: "idle", latency_ms: -1 },
        { name: "box", ip: "100.64.0.9", online: false, path: "idle", latency_ms: -1 },
      ],
      { consoles: [{ host: "192.0.2.9", ip: "100.64.0.9" }], profiles: [{ id: "192.0.2.9", name: "Den", host: "192.0.2.9" }] },
    );
    expect(rows.map((r) => [r.ip, r.kind, r.rosterName])).toEqual([
      ["100.64.0.9", "ps4", "Den"],
      ["100.64.0.3", "computer", null],
    ]);
    expect(deviceStatus({ online: true, path: "direct", latency_ms: 3.6 })).toEqual({ kind: "direct", ms: 4 });
  });
  it("the PS4's list ticks and unticks one", () => {
    expect(allowList({ allow: "100.64.0.5, 100.64.0.6," })).toEqual(["100.64.0.5", "100.64.0.6"]);
    expect(toggleAllowed(["a", "b"], "a", false)).toEqual(["b"]);
    expect(toggleAllowed(["a"], "a", true)).toEqual(["a"]);
  });
});

describe("what is typed", () => {
  it("ports: never the helper's own, and no nonsense", () => {
    expect(parseExtraPorts("2121, 2122-2130 2121")).toEqual({ ok: true, list: "2121,2122-2130" });
    for (const port of [9131, 9132, 9133, 9134]) {
      expect(parseExtraPorts(String(port))).toMatchObject({ ok: false, err: "reserved", port });
    }
    expect(parseExtraPorts("70000")).toMatchObject({ ok: false, err: "bad" });
    expect(parseExtraPorts("1-2000")).toMatchObject({ ok: false, err: "too_many" });
  });
  it("public addresses only", () => {
    expect(parseExtraEndpoints("203.0.113.5:40000")).toEqual({ ok: true, list: "203.0.113.5:40000" });
    expect(parseExtraEndpoints("192.168.1.2:1")).toMatchObject({ ok: false, err: "not_public" });
    expect(parseExtraEndpoints("[2001:db8::1]:1")).toMatchObject({ ok: false, err: "ipv6" });
  });
});

describe("this device", () => {
  it("asks about the Tailscale app once, while nothing is set up", () => {
    const system = { detected: true, ip: "100.64.0.2", iface: "utun4", choice: "" as const };
    expect(shouldAskSystemChoice({ ...base, system })).toBe(true);
    expect(shouldAskSystemChoice({ ...base, system: { ...system, choice: "system" } })).toBe(false);
    expect(shouldAskSystemChoice({ ...base, signed_in: true, system })).toBe(false);
    expect(shouldAskSystemChoice(null)).toBe(false);
  });
  it("says what is wrong instead of connecting for ever", () => {
    const keys = (st: Parameters<typeof tailnetProblems>[0], ms = 0) => tailnetProblems(st, ms).map((p) => p.key);
    expect(keys({ state: "running" })).toEqual([]);
    expect(keys({ state: "backoff", error: "connection error" })).toEqual(["tn_err_unreachable"]);
    expect(keys({ state: "backoff", error: "connection error (errno 61)" })).toEqual(["tn_err_unreachable"]);
    expect(keys({ state: "signed-out" })).toEqual(["tn_err_signed_out"]);
    expect(keys({ state: "connecting" }, TAILNET_SLOW_MS)).toEqual(["tn_slow"]);
    expect(expiryDays(1000 + 2 * 86400, 1000)).toBe(2);
    expect(expiryDays(1000 + 30 * 86400, 1000)).toBeNull();
  });
});
