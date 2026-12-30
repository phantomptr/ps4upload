import { expect, test, type Page } from "@playwright/test";
import { colour, deviceBridge, GREEN, seen, split } from "./fixtures/androidVideo";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";
import { streamSocket, streaming } from "./fixtures/rooms";

// A PlayStation Portal, in a friend's game and in Play: its own controls play, so the on-screen
// controller stays away. Where, in a friend's game, the web view reports no controller the guest had nothing to play
// with: there the hint offers the on-screen one. An ordinary phone shows it by itself, as before.

const LINK = "http://192.0.2.9:19310/join#i=00112233445566778899aabbccddeeff&n=Ann";
const agent = (device: string) =>
  `Mozilla/5.0 (Linux; Android 13; ${device}; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/109.0.5414.123 Safari/537.36`;
const PORTAL = agent("Bengal for arm64 Build/7.3.0-20261002.r1-rel");
const PHONE = agent("Pixel 9 Build/BP2A.250605.031");

/** In a friend's game, full screen as a touch screen held sideways opens it. */
async function join(page: Page, { pad = false, always = false, picture = false } = {}) {
  await page.addInitScript(
    ({ pad, always }) => {
      window.localStorage.setItem("ps4upload.join.name", "Ben");
      window.localStorage.setItem("ps4upload.join.guided", "1");
      if (always) {
        window.localStorage.setItem("ps4upload.rp_prefs.v1", JSON.stringify({ touchControls: "on" }));
        // Chosen with this version: only one an older version saved is dropped.
        window.localStorage.setItem("ps4upload.rp_portal_pad.v1", "1");
      }
      const own = {
        id: "Wireless Controller (Vendor: 054c Product: 0ce6)",
        index: 0,
        connected: true,
        mapping: "standard",
        timestamp: 1,
        axes: [0, 0, 0, 0],
        buttons: Array.from({ length: 18 }, () => ({ pressed: false, touched: false, value: 0 })),
      };
      navigator.getGamepads = () => (pad ? [own] : []) as unknown as (Gamepad | null)[];
    },
    { pad, always },
  );
  await mockEngine(page);
  await page.routeWebSocket(/\/api\/join\/relay/, (ws) => {
    ws.onMessage((m) => {
      if (typeof m !== "string") return;
      const v = JSON.parse(m) as { hello?: unknown; ping?: number };
      if (v.ping !== undefined) return void ws.send(JSON.stringify({ pong: v.ping }));
      if (!v.hello) return;
      ws.send(JSON.stringify({ stage: "joined", player: 2, token: "APP", hevc: false }));
      ws.send(JSON.stringify({ status: { player: 2, state: "playing", rtt_ms: 12, host: "Ann" } }));
      if (!picture) return;
      const { header, au } = split();
      ws.send(Buffer.concat([Buffer.from([0]), header]));
      const timer = setInterval(() => ws.send(Buffer.concat([Buffer.from([1]), au])), 50);
      ws.onClose(() => clearInterval(timer));
    });
  });
  await page.goto(`/#/play?join=${encodeURIComponent(LINK)}`);
  await page.getByTestId("join-invite-go").click({ timeout: 30_000 });
  await expect(page.getByTestId("join-player")).toContainText("Player 2", { timeout: 30_000 });
}

const onScreen = (page: Page) => page.getByTestId("rp-touch");
const offer = (page: Page) => page.getByRole("button", { name: "Show the on-screen controller" });

test("the page's PS button goes once the controller's own gets through, and comes back without it", async ({ page }) => {
  await join(page, { pad: true });
  const ps = page.getByTestId("join-ps");
  await expect(ps).toBeVisible();
  const press = (down: boolean) =>
    page.evaluate((down) => {
      const b = navigator.getGamepads()[0]!.buttons[16] as { pressed: boolean; value: number };
      b.pressed = down;
      b.value = down ? 1 : 0;
    }, down);
  await press(true);
  await expect(ps).toHaveCount(0);
  await press(false);
  await expect(ps).toHaveCount(0);
  // Another controller, whose PS button nobody has seen here.
  await page.evaluate(() => void Object.assign(navigator.getGamepads()[0]!, { id: "Some other pad" }));
  await expect(ps).toBeVisible();
});

test.describe("a PlayStation Portal", () => {
  test.use({ userAgent: PORTAL, viewport: { width: 960, height: 540 }, hasTouch: true, isMobile: true });

  test("a friend's game shows through the page, decoded by the device", async ({ page }) => {
    await deviceBridge(page);
    await page.addInitScript(() => {
      VideoDecoder.isConfigSupported = (config: VideoDecoderConfig) => Promise.resolve({ supported: false, config });
      if (typeof MediaSource !== "undefined") MediaSource.isTypeSupported = () => false;
    });
    await join(page, { pad: true, picture: true });
    await expect.poll(async () => (await seen(page)).fed.length, { timeout: 15_000 }).toBeGreaterThan(5);
    const s = await seen(page);
    const { header, au } = split();
    expect(s.opened).toEqual(["1280x720@60"]);
    expect(s.fed[0]).toMatchObject({ key: true, bytes: header.length + au.length });
    const box = (await page.getByTestId("watch-canvas").boundingBox())!;
    await expect.poll(() => colour(page, box.x + box.width / 2, box.y + box.height / 2)).toBe(GREEN);
    await expect(page.getByText("The picture could not be played here.")).toHaveCount(0);
  });

  test("its controls are reported: no on-screen controller, and none offered", async ({ page }) => {
    await join(page, { pad: true });
    await expect(page.getByTestId("join-pad")).toContainText("Your controller is ready");
    await expect(onScreen(page)).toHaveCount(0);
    await expect(offer(page)).toHaveCount(0);
  });

  test("none is reported: a button shows the on-screen controller", async ({ page }) => {
    await join(page);
    await expect(offer(page)).toBeVisible();
    await expect(onScreen(page)).toHaveCount(0);
    // It has a controller: nothing about connecting one, or about a keyboard.
    await expect(page.getByTestId("join-pad")).not.toContainText("Connect a controller");
    await expect(page.getByTestId("join-pad-keys")).toHaveCount(0);
    // It stays while the other buttons are hidden: there is nothing else to press.
    await expect(page.getByTestId("join-show-controls")).toBeVisible({ timeout: 10_000 });
    await expect(page.getByTestId("join-pad")).toHaveCSS("opacity", "1");
    expect((await offer(page).boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await offer(page).tap();
    await expect(onScreen(page)).toBeVisible();
    await expect(offer(page)).toHaveCount(0);
  });

  test("out of full screen the button goes back to it, where the controller is", async ({ page }) => {
    await join(page);
    const stage = page.getByTestId("join-stage-view");
    await expect(stage).toHaveClass(/fixed/, { timeout: 10_000 });
    await page.getByTestId("join-show-controls").tap();
    await page.getByTestId("join-full").tap();
    await expect(stage).not.toHaveClass(/fixed/);
    await offer(page).tap();
    await expect(stage).toHaveClass(/fixed/);
    await expect(onScreen(page)).toBeVisible();
  });

  test("set to Always in Play: no need to ask", async ({ page }) => {
    await join(page, { always: true });
    await expect(onScreen(page)).toBeVisible();
    await expect(offer(page)).toHaveCount(0);
  });

  test("Play: no on-screen controller unless it is switched on, and never 'View only'", async ({ page }) => {
    await seedConsole(page);
    await mockEngine(page, (p) => streaming(p));
    await streamSocket(page);
    await openScreen(page, "/play", "Play");
    await page.getByRole("button", { name: "Show it here" }).tap();
    const stage = page.getByTestId("rp-stage");
    await expect(page.getByTestId("rp-toolbar")).toBeVisible();
    await expect(page.getByTestId("rp-touch-in-full")).toHaveCount(0);
    await page.getByTestId("rp-fullscreen").filter({ visible: true }).tap();
    await expect(stage).toHaveAttribute("data-full", /./);
    await expect(onScreen(page)).toHaveCount(0);
    // The picture has the keys, and there is neither a keyboard nor a mouse: nothing about them
    // is said on it (reported from a real one: "Ctrl+Alt to release" sat on the picture).
    await stage.tap({ position: { x: 60, y: 200 } });
    await expect.poll(() => page.evaluate(() => !!document.querySelector('[data-testid="rp-stage"]')?.contains(document.activeElement))).toBe(true);
    await expect(page.getByTestId("rp-kbm-chip")).toHaveCount(0);

    // The menu still has the switch.
    await page.getByTestId("rp-menu-handle").tap();
    await page.getByTestId("rp-menu-touch").tap();
    await expect(onScreen(page)).toHaveCount(1);
    // Back on the page, with it switched on: the text stays away.
    if ((await page.getByTestId("rp-menu").count()) === 0) await page.getByTestId("rp-menu-handle").tap();
    await page.getByTestId("rp-menu").getByTestId("rp-fullscreen").tap();
    await expect(page.getByTestId("rp-toolbar")).toBeVisible();
    await expect(page.getByTestId("rp-touch-in-full")).toHaveCount(0);
  });
});

test.describe("an ordinary phone", () => {
  test.use({ userAgent: PHONE, viewport: { width: 915, height: 412 }, hasTouch: true, isMobile: true });

  test("shows the on-screen controller by itself", async ({ page }) => {
    await join(page);
    await expect(onScreen(page)).toBeVisible();
    await expect(offer(page)).toHaveCount(0);
  });

  test("a controller connected: it stays away, and is not offered", async ({ page }) => {
    await join(page, { pad: true });
    await expect(page.getByTestId("join-pad")).toContainText("Your controller is ready");
    await expect(onScreen(page)).toHaveCount(0);
    await expect(offer(page)).toHaveCount(0);
  });
});
