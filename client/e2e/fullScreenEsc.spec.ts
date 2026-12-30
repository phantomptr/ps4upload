import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";
import { streaming } from "./fixtures/rooms";

// Esc in full screen with the mouse captured: a quick Esc is the game's, and full screen and the
// capture stay; holding it leaves. The Windows app fills the screen with its window, where a web view
// ends the pointer lock on Esc by itself. Headless Chromium never does that, so the page here gets a
// web view that behaves as headed Chromium was measured to with real key presses: the lock ends and
// the page sees neither the keydown nor the keyup.

type WebView = "takes_esc" | "app_keeps_esc";
const CIRCLE = 2;

async function play(page: Page, view: WebView): Promise<number[]> {
  await page.addInitScript((view) => {
    const ua = navigator.userAgent.replace(/\([^)]*\)/, "(Windows NT 10.0; Win64; x64)");
    Object.defineProperty(navigator, "userAgent", { get: () => ua });
    const w = window as unknown as Record<string, unknown>;
    const callbacks = new Map<number, (e: unknown) => void>();
    const listeners = new Map<string, number>();
    const seen = { windowFull: false, keep: false };
    w.__seen = seen;
    let id = 0;
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args: Record<string, unknown>) => {
        if (cmd === "plugin:window|set_fullscreen") seen.windowFull = !!args.value;
        if (cmd === "esc_keep") seen.keep = !!args.on;
        if (cmd === "plugin:event|listen") listeners.set(String(args.event), Number(args.handler));
        return null;
      },
      transformCallback: (fn: (e: unknown) => void) => {
        callbacks.set(++id, fn);
        return id;
      },
      unregisterCallback: () => {},
      convertFileSrc: (p: string) => p,
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      plugins: {},
    };
    w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
    let eaten = false;
    let kept = false;
    const swallow = (e: Event) => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    const toApp = (down: boolean, repeat: boolean) =>
      callbacks.get(listeners.get("esc-kept") ?? -1)?.({ event: "esc-kept", id: 0, payload: { down, repeat } });
    window.addEventListener(
      "keydown",
      (e) => {
        if (e.code !== "Escape" || !e.isTrusted) return;
        if (view === "app_keeps_esc" && (kept || seen.keep)) {
          swallow(e);
          toApp(true, kept);
          kept = true;
        } else if (document.pointerLockElement) {
          document.exitPointerLock();
          eaten = true;
          swallow(e);
        }
      },
      true,
    );
    window.addEventListener(
      "keyup",
      (e) => {
        if (e.code !== "Escape" || !e.isTrusted) return;
        if (kept) toApp(false, false);
        if (kept || eaten) swallow(e);
        kept = eaten = false;
      },
      true,
    );
  }, view);
  await seedConsole(page);
  await mockEngine(page, (p) => streaming(p));
  const pads: number[] = [];
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    ws.onMessage((m) => {
      if (typeof m !== "string" && m.length === 20 && m[0] === 0x50) pads.push(m.readUInt32LE(1));
    });
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  await openScreen(page, "/play", "Play");
  await page.getByRole("button", { name: "Show it here" }).click();
  await page.getByTestId("rp-fullscreen").click();
  const stage = page.getByTestId("rp-stage");
  await expect(stage).toHaveAttribute("data-full", /.+/);
  await stage.click({ position: { x: 40, y: 300 } });
  await expect.poll(() => locked(page)).toBe(true);
  // The app knows it too, not only the browser: the event comes a moment after the lock.
  await expect.poll(() => page.evaluate(() => (window as unknown as { __seen: { keep: boolean } }).__seen.keep)).toBe(true);
  return pads;
}

const locked = (page: Page) => page.evaluate(() => !!document.pointerLockElement);
/** Asked once: the card goes by itself after a while, so waiting for it to be gone says nothing. */
const windowCard = (page: Page) => page.locator('[data-testid="rp-kbm-card"][data-reason="esc_window"]').count();
const full = (page: Page) => page.getByTestId("rp-stage").getAttribute("data-full");

test("the app keeps Esc for the game: Circle, the mouse stays, holding it leaves", async ({ page }) => {
  const pads = await play(page, "app_keeps_esc");
  await page.keyboard.press("Escape", { delay: 60 });
  await expect.poll(() => pads.some((b) => (b & CIRCLE) !== 0)).toBe(true);
  await expect.poll(() => pads.at(-1)).toBe(0);
  expect(await locked(page)).toBe(true);
  expect(await full(page)).toBeTruthy();

  const before = pads.length;
  // Held for as long as it takes, not for a time that a busy machine can miss.
  await page.keyboard.down("Escape");
  await expect.poll(() => full(page)).toBeFalsy();
  await page.keyboard.up("Escape");
  expect(await locked(page)).toBe(false);
  expect(pads.slice(before).some((b) => (b & CIRCLE) !== 0)).toBe(false);
  // Given back: Esc is the web view's again.
  await expect.poll(() => page.evaluate(() => (window as unknown as { __seen: { keep: boolean } }).__seen.keep)).toBe(false);
});

test("full screen left by holding Esc: no card that says to play in full screen instead", async ({ page }) => {
  await play(page, "app_keeps_esc");
  await page.keyboard.down("Escape");
  await expect.poll(() => full(page)).toBeFalsy();
  await page.keyboard.up("Escape");
  await expect.poll(() => locked(page)).toBe(false);
  await page.waitForTimeout(300);
  expect(await windowCard(page)).toBe(0);
});

test("a web view that takes Esc: still Circle, once, and the next key has the mouse again", async ({ page }) => {
  const pads = await play(page, "takes_esc");
  await page.keyboard.press("Escape", { delay: 60 });
  await expect.poll(() => pads.filter((b, i) => (b & CIRCLE) !== 0 && !((pads[i - 1] ?? 0) & CIRCLE)).length).toBe(1);
  expect(await full(page)).toBeTruthy();
  expect(await locked(page)).toBe(false);
  // This computer's cursor does not show over the game's menu meanwhile.
  const stage = page.getByTestId("rp-stage");
  await expect(stage).toHaveCSS("cursor", "none");
  // Nor does the stream's bar, under a cursor that is hidden, or a card about playing in a window.
  const bar = page.getByTestId("rp-settings-button").locator("xpath=ancestor::div[contains(@class,'transition-opacity')][1]");
  await page.mouse.move(300, 300);
  await page.mouse.move(340, 320);
  await page.waitForTimeout(400);
  expect(await bar.evaluate((el) => getComputedStyle(el).opacity)).toBe("0");
  expect(await windowCard(page)).toBe(0);
  await page.keyboard.press("Enter");
  await expect.poll(() => locked(page)).toBe(true);

  // Taken once more: Ctrl+Alt gives the mouse and the keys back, the cursor shows and the bar comes.
  await page.keyboard.press("Escape", { delay: 60 });
  await expect(stage).toHaveCSS("cursor", "none");
  await page.keyboard.down("Control");
  await page.keyboard.down("Alt");
  await page.keyboard.up("Alt");
  await page.keyboard.up("Control");
  await expect(stage).not.toHaveCSS("cursor", "none");
  await expect(bar).toHaveCSS("opacity", "1");
  expect(await locked(page)).toBe(false);
});
