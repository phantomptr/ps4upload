import { expect, test, type Page } from "@playwright/test";
import { colour, deviceBridge, GREEN, seen, split } from "./fixtures/androidVideo";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";

// The Android app on a device whose WebView has no H.264 (a PlayStation Portal). The device
// decodes the picture itself and shows it behind the page (lib/androidVideo.ts). Here the app's bridge
// is acted out: its "surface" is a green box under the whole page, so the page has to be see-through
// where the picture is, and nowhere else, to show it. No engine runs and no PS4 is contacted.

/** A binary record as the engine sends it: `[kind][flags][u64 engine µs][payload]` (rp_ws.rs). */
const record = (kind: number, payload: Buffer) => {
  const head = Buffer.alloc(10);
  head[0] = kind;
  head[1] = kind === 1 ? 1 : 0;
  head.writeBigUInt64BE(BigInt(Date.now()) * 1000n, 2);
  return Buffer.concat([head, payload]);
};

async function start(page: Page, o: { webCodecs: boolean; bridge?: boolean }) {
  await seedConsole(page);
  await page.addInitScript(
    ({ webCodecs }) => {
      const w = window as unknown as Record<string, unknown>;
      if (!webCodecs) for (const k of ["VideoDecoder", "EncodedVideoChunk", "MediaSource", "ManagedMediaSource"]) delete w[k];
      else VideoDecoder.isConfigSupported = (config: VideoDecoderConfig) => Promise.resolve({ supported: false, config });
    },
    { webCodecs: o.webCodecs },
  );
  if (o.bridge !== false) await deviceBridge(page);
  const starts: string[] = [];
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/rp/status")
      return { body: { registered: true, nickname: "PS4-123", session: starts.length ? "streaming" : "idle", session_id: starts.length } };
    if (path === "/api/ps4/rp/start") {
      starts.push(path);
      return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    }
    return undefined;
  });
  const { header, au } = split();
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    ws.onMessage(() => undefined);
    ws.send(JSON.stringify({ stage: "streaming" }));
    ws.send(record(0, header));
    const timer = setInterval(() => ws.send(record(1, au)), 50);
    ws.onClose(() => {
      clearInterval(timer);
      void ws.close();
    });
  });
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-start").click();
  return { starts, header, au };
}

for (const webCodecs of [true, false]) {
  test(`the device's picture shows through the page, ${webCodecs ? "WebCodecs without H.264" : "no WebCodecs at all"}`, async ({ page }) => {
    await page.setViewportSize({ width: 1920, height: 1080 });
    const { header, au } = await start(page, { webCodecs });
    await expect.poll(async () => (await seen(page)).fed.length, { timeout: 15_000 }).toBeGreaterThan(5);
    const s = await seen(page);
    expect(s.opened).toHaveLength(1);
    // A key frame goes in whole: the parameter sets, then the picture, as they came (Annex B).
    expect(s.fed[0]).toMatchObject({ key: true, bytes: header.length + au.length });
    expect(s.fed[0].head).toMatch(/^0,0,(0,)?1/);

    const stage = page.getByTestId("rp-stage");
    const box = (await stage.boundingBox())!;
    await expect.poll(() => colour(page, box.x + box.width / 2, box.y + box.height / 2)).toBe(GREEN);
    // Beside the player the page is what it was.
    expect(await colour(page, box.x + 5, box.y - 5)).not.toBe(GREEN);

    expect((await seen(page)).black).toBe(false);
    // The page never has the picture, so it offers no screenshot and no clip of it.
    await expect(page.getByTestId("rp-screenshot")).toHaveCount(0);
    await expect(page.getByTestId("rp-record")).toHaveCount(0);
    // Over the whole window: only the picture and the player's own controls, black around it.
    await page.getByTestId("rp-fullscreen").click();
    await expect(stage).toHaveAttribute("data-full", /.+/);
    for (const [x, y] of [
      [0.5, 0.5],
      [0.1, 0.35],
      [0.9, 0.65],
    ])
      await expect.poll(() => colour(page, 1920 * x, 1080 * y), { message: `${x}, ${y}` }).toBe(GREEN);
    expect((await seen(page)).black).toBe(true);
    if (process.env.RP_SCREENS_SHOTS) await page.screenshot({ path: `${process.env.RP_SCREENS_SHOTS}/android-video-${webCodecs}.png` });
  });
}

test("the page is as it was once the stream ended", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await start(page, { webCodecs: true });
  await expect.poll(async () => (await seen(page)).fed.length, { timeout: 15_000 }).toBeGreaterThan(2);
  await expect(page.locator("[data-rp-see-through]").first()).toBeAttached();
  await page.getByTestId("rp-stop").first().click();
  await expect.poll(async () => (await seen(page)).closed).toBeGreaterThan(0);
  await expect(page.locator("[data-rp-see-through], [data-rp-behind]")).toHaveCount(0);
});

test("without the app's bridge it still says that there is no decoder", async ({ page }) => {
  const { starts } = await start(page, { webCodecs: true, bridge: false });
  await expect(page.getByText(/no H\.264 video decoder/).first()).toBeVisible({ timeout: 15_000 });
  // Found out before the PS4 is asked for anything.
  expect(starts).toEqual([]);
});
