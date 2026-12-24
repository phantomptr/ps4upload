// Tailscale, against the made-up engine: signing this device in, putting the PS4 on Tailscale, the
// list of devices it lets in, the PS4s found there, and the "via Tailscale" chip. No engine runs, no
// Tailscale network is joined and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const OFF = { ok: true, enabled: false, signed_in: false, state: "off", login_url: "", ip: "", name: "", peers: [], consoles: [], backend: "none", system: { detected: false, choice: "" } };
const LOGIN = "https://login.tailscale.com/a/0123456789";
const PEERS = [
  { name: "laptop-ps4u.tail1.ts.net.", ip: "100.64.0.3", online: true, path: "idle", latency_ms: -1 },
  { name: "pixel-9-ps4u.tail1.ts.net.", ip: "100.64.0.4", online: false, path: "idle", latency_ms: -1 },
];
const ON = { ...OFF, enabled: true, signed_in: true, state: "running", ip: "100.64.0.3", name: "laptop-ps4u.", backend: "builtin" };

test("this device signs in with a link and a QR code, then shows its address", async ({ page }) => {
  const { errors } = watchErrors(page);
  let st: object = OFF;
  const ops: string[] = [];
  page.on("request", (r) => {
    if (r.method() === "POST" && new URL(r.url()).pathname === "/api/tailnet") ops.push(String(bodyOf(r).op));
  });
  await mockEngine(page, (path, req) => {
    if (path !== "/api/tailnet") return undefined;
    if (req.method() === "POST") st = bodyOf(req).op === "enable" ? { ...ON, state: "needs-login", ip: "", login_url: LOGIN } : OFF;
    return { body: st };
  });
  await openScreen(page, "/settings#tailscale", "Settings");
  const card = page.getByTestId("tailscale-settings");
  await card.getByTestId("app-tailnet-enable").click();
  await expect(card.getByTestId("app-tailnet-login")).toBeVisible();
  await expect(card.getByTestId("app-tailnet-login-qr")).toBeVisible();
  st = { ...ON, peers: PEERS };
  await expect(card.getByTestId("app-tailnet-on-as")).toContainText("100.64.0.3", { timeout: 15_000 });
  await expect(card).toContainText("pixel-9-ps4u");
  expect(ops).toEqual(["enable"]);
  expect(errors).toEqual([]);
});

test("Put this PS4 on Tailscale is off until pressed, and lets in only the ticked devices", async ({ page }) => {
  const { errors } = watchErrors(page);
  const ps4Off = { ok: true, enabled: false, signed_in: false, state: "off", login_url: "", ip: "", name: "", peers: [], allow_mode: "listed", allow: "" };
  let ps4: Record<string, unknown> = ps4Off;
  const ops: Record<string, unknown>[] = [];
  page.on("request", (r) => {
    if (r.method() === "POST" && new URL(r.url()).pathname === "/api/ps4/tailnet") ops.push(bodyOf(r));
  });
  await mockEngine(page, (path, req) => {
    if (path === "/api/tailnet") return { body: ON };
    if (path !== "/api/ps4/tailnet") return undefined;
    if (req.method() === "POST") {
      const b = bodyOf(req);
      if (b.op === "enable") ps4 = { ...ps4, enabled: true, signed_in: true, state: "running", ip: "100.64.0.9", name: "den-ps4u.", peers: PEERS };
      if (b.op === "allow") ps4 = { ...ps4, allow: b.allow };
    }
    return { body: ps4 };
  });
  await seedConsole(page);
  await openScreen(page, "/connection", "Consoles");
  await expect(page.getByTestId("tailnet-panel")).toHaveCount(0);
  await page.getByTestId("consoles-reach-tailscale-toggle").click();
  const panel = page.getByTestId("tailnet-panel");
  await expect(panel.getByTestId("tailnet-enable")).toHaveText("Put this PS4 on Tailscale");
  expect(ops).toEqual([]);
  await panel.getByTestId("tailnet-enable").click();
  await expect(panel.getByTestId("tailnet-on-as")).toContainText("100.64.0.9");
  await expect(panel.getByTestId("tailnet-allow-empty")).toBeVisible();
  await panel.getByRole("checkbox", { name: "laptop-ps4u" }).click();
  await expect(panel.getByRole("checkbox", { name: "laptop-ps4u" })).toBeChecked();
  expect(ops.map((o) => [o.op, o.addr])).toEqual([["enable", TEST_PS4.addr], ["allow", TEST_PS4.addr]]);
  expect(ops[1]).toMatchObject({ allow_mode: "listed", allow: "100.64.0.3" });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  expect(errors).toEqual([]);
});

test("away from home the bar says via Tailscale, and a PS4 found there is one press to add", async ({ page }) => {
  await mockEngine(page, (path) => {
    if (path === "/api/tailnet") return { body: { ...ON, consoles: [{ host: TEST_PS4.addr, ip: "100.64.0.9", name: "den", via: "direct", latency_ms: 12.3 }] } };
    if (path === "/api/tailnet/consoles")
      return { body: { ok: true, consoles: [
        { name: "den", tailnet_name: "den-ps4u", tailnet_ip: "100.64.0.9", lan_host: TEST_PS4.addr, reachable: true, kind: "ps4" },
        { name: "attic", tailnet_name: "attic-ps4u", tailnet_ip: "100.64.0.8", lan_host: null, reachable: true, kind: "ps4" },
      ] } };
    return undefined;
  });
  await seedConsole(page);
  await openScreen(page, "/connection", "Consoles");
  await expect(page.getByTestId("tailnet-chip")).toHaveText("via Tailscale (direct, 12 ms)");
  const found = page.getByTestId("found-on-tailscale");
  // The one already on the list is not offered again.
  await expect(found.getByRole("listitem")).toHaveCount(1);
  await found.getByRole("button", { name: "Add" }).click();
  await expect(found).toHaveCount(0);
  // Its home address is not known yet: Tailscale's is on its own line.
  const card = page.getByRole("article", { name: "attic" });
  await expect(card.getByTestId("consoles-reach-home")).toContainText("Not known yet");
  await expect(card.getByTestId("consoles-reach-tailscale")).toContainText("100.64.0.8");
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 } });
  test("the panel and the settings fit", async ({ page }) => {
    await mockEngine(page, (path) => {
      if (path === "/api/tailnet") return { body: { ...ON, peers: PEERS } };
      if (path === "/api/ps4/tailnet")
        return { body: { ok: true, enabled: true, signed_in: true, state: "running", ip: "100.64.0.9", name: "den-ps4u.", peers: PEERS, allow_mode: "listed", allow: "100.64.0.3", key_expiry: 0, udp_port: 41641, hostname: "den-ps4u",
          blocked_recent: [{ ip: "100.64.0.4", name: "pixel-9-ps4u.", port: 9130, proto: "tcp", count: 1, first: 1, last: 1 }],
          extra_ports: { on: false, all: false, list: "", ftp: false, active: 0, total: 0, refused: 0 }, extra_endpoints: { list: "", max: 4, hits: 0 } } };
      return undefined;
    });
    await seedConsole(page);
    const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
    await openScreen(page, "/connection", "Consoles");
    await page.getByTestId("consoles-reach-tailscale-toggle").click();
    await expect(page.getByTestId("tailnet-blocked")).toContainText("pixel-9-ps4u tried to reach this PS4 over Tailscale.");
    expect(await fits()).toBe(true);
    if (process.env.PS4UPLOAD_E2E_SHOTS) await page.getByTestId("tailnet-panel").screenshot({ path: `${process.env.PS4UPLOAD_E2E_SHOTS}/ps4.png` });
    await openScreen(page, "/settings#tailscale", "Settings");
    await expect(page.getByTestId("app-tailnet-on-as")).toBeVisible();
    expect(await fits()).toBe(true);
    if (process.env.PS4UPLOAD_E2E_SHOTS) await page.getByTestId("tailscale-settings").screenshot({ path: `${process.env.PS4UPLOAD_E2E_SHOTS}/settings.png` });
  });
});
