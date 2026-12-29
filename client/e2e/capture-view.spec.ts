// Screenshots & clips looked at before they are downloaded, in a browser and on a phone, and Share in
// the Android app. Against the made-up engine and a made-up app shell: no PS4 is contacted.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { devices, expect, test, type Page } from "@playwright/test";
import { FAILED_500, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const SHOT = "/user/av_contents/photo/NPXS20001/CUSA07211/0b2/20261228101010.jpg";
const CLIP = "/user/av_contents/video/NPXS20001/CUSA07211/0b2/20261228111111.mp4";
const BROKEN = "/user/av_contents/video/NPXS20001/CUSA07211/0b2/20261228090909.mp4";
const clip = readFileSync(fileURLToPath(new URL("./fixtures/clip.webm", import.meta.url)));
const picture = readFileSync(fileURLToPath(new URL("../public/logo-square.png", import.meta.url)));

const item = (path: string, kind: string, mtime: number) => ({ path, name: path.split("/").pop(), kind, game: "Game One", size: 2022, mtime, location: "internal", deletable: true });

/** The captures and their bytes. What is asked for is kept: `inline` is one to look at. */
async function setup(page: Page, hold?: Promise<void>): Promise<string[]> {
  const asked: string[] = [];
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/captures"
      ? { body: { items: [item(SHOT, "photo", 1767225602), item(CLIP, "video", 1767225601), item(BROKEN, "video", 1767225600)], truncated: false } }
      : undefined,
  );
  await page.route(
    (u) => u.pathname === "/api/ps4/captures/file",
    async (route) => {
      const q = new URL(route.request().url()).searchParams;
      const path = q.get("path") ?? "";
      const download = q.get("download") === "1";
      asked.push(`${download ? "download" : "inline"} ${path}`);
      if (download) await hold;
      if (path === SHOT) return route.fulfill({ contentType: "image/png", body: picture });
      return route.fulfill({ contentType: "video/mp4", body: path === CLIP ? clip : clip.subarray(0, 40) });
    },
  );
  return asked;
}

const viewer = (page: Page) => page.getByTestId("capture-viewer");
const showsTheShot = (page: Page) =>
  expect.poll(() => viewer(page).locator("img").evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);

test("a browser shows a screenshot and plays a clip without downloading either", async ({ page }) => {
  const asked = await setup(page);
  await openScreen(page, "/captures", "Screenshots & Clips");
  await page.getByRole("button", { name: "Open 20261228101010.jpg" }).click();
  await showsTheShot(page);
  // Share is the Android app's.
  await expect(page.getByTestId("capture-share")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.getByRole("tab", { name: "Video clips" }).click();
  await page.getByRole("button", { name: "Open 20261228111111.mp4" }).click();
  await expect.poll(() => viewer(page).locator("video").evaluate((v: HTMLVideoElement) => v.videoWidth)).toBe(64);
  expect(asked.every((a) => a.startsWith("inline "))).toBe(true);
});

test("a clip that can't be played says so, and the next one is not held to it", async ({ page }) => {
  await setup(page);
  await page.goto("/#/captures?tab=videos");
  await page.getByRole("button", { name: "Open 20261228090909.mp4" }).click();
  await expect(viewer(page).getByRole("alert")).toHaveText("This clip can't be played here. Download it to watch it in another app.");
  await expect(viewer(page).getByRole("button", { name: "Download" })).toBeEnabled();
  await viewer(page).getByRole("button", { name: "Next" }).click();
  await expect(viewer(page).locator("video")).toBeVisible();
  await expect(viewer(page).getByRole("alert")).toHaveCount(0);
});

test.describe("in the Android app", () => {
  const { userAgent, viewport, isMobile, hasTouch } = devices["Pixel 7"];
  test.use({ userAgent, viewport, isMobile, hasTouch });

  /** The app's shell: keeps what the page asks of it. */
  async function shell(page: Page) {
    await page.addInitScript(() => {
      const w = window as unknown as Record<string, unknown>;
      const calls: unknown[] = [];
      let id = 0;
      w.__calls = calls;
      w.__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args: Record<string, unknown> | Uint8Array) => {
          if (cmd.startsWith("share_sheet") || cmd === "plugin:fs|open") calls.push(args instanceof Uint8Array ? [cmd] : [cmd, args.path ?? args.name]);
          if (cmd === "share_sheet_new") return "/cache/share/1/shot.jpg";
          if (cmd === "plugin:fs|open") return 7;
          if (cmd === "plugin:fs|write") return (args as { data: ArrayLike<number> }).data.length;
          return null;
        },
        transformCallback: () => ++id,
        unregisterCallback: () => {},
        convertFileSrc: (p: string) => p,
        metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
        plugins: {},
      };
      w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
    });
  }
  const calls = (page: Page) => page.evaluate(() => (window as unknown as { __calls: [string, unknown?][] }).__calls);

  test("Share copies the capture into the app and opens the phone's share sheet", async ({ page }) => {
    await shell(page);
    const asked = await setup(page);
    await page.goto("/#/captures");
    await page.getByRole("button", { name: "Open 20261228101010.jpg" }).tap();
    await showsTheShot(page);
    await page.getByTestId("capture-share").tap();
    await expect.poll(async () => (await calls(page)).at(-1)).toEqual(["share_sheet_open", "/cache/share/1/shot.jpg"]);
    expect((await calls(page))[0]).toEqual(["share_sheet_new", "20261228101010.jpg"]);
    expect(asked).toContain(`download ${SHOT}`);
    await expect(page.getByTestId("capture-share")).toHaveText("Share");
    // Every button of the viewer is in the window.
    for (const b of await viewer(page).getByRole("button").all()) {
      const box = (await b.boundingBox())!;
      expect(box.x + box.width).toBeLessThanOrEqual(viewport.width);
    }
  });

  test("closing the viewer stops a share, and no copy stays", async ({ page }) => {
    let release = () => {};
    await shell(page);
    await setup(page, new Promise<void>((r) => (release = r)));
    await page.goto("/#/captures");
    await page.getByRole("button", { name: "Open 20261228101010.jpg" }).tap();
    await page.getByTestId("capture-share").tap();
    await expect(page.getByTestId("capture-share")).toHaveText("Share0%");
    await page.getByTestId("dialog-close").tap();
    release();
    await expect.poll(async () => (await calls(page)).map(([cmd]) => cmd)).toEqual(["share_sheet_new", "share_sheet_discard"]);
  });

  test("a share that fails says why", async ({ page }) => {
    const { allow } = watchErrors(page);
    allow(FAILED_500);
    await shell(page);
    await setup(page);
    await page.route(
      (u) => u.pathname === "/api/ps4/captures/file" && u.searchParams.get("download") === "1",
      (route) => route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "x", reason: "internal" }) }),
    );
    await page.goto("/#/captures");
    await page.getByRole("button", { name: "Open 20261228101010.jpg" }).tap();
    await page.getByTestId("capture-share").tap();
    await expect(viewer(page).getByRole("alert")).toBeVisible();
    expect((await calls(page)).map(([cmd]) => cmd)).toEqual(["share_sheet_new", "share_sheet_discard"]);
  });
});
