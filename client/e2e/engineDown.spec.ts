// The red "engine is not answering" banner, against a made-up engine (fixtures/engine.ts) and a
// browser clock the test moves: a miss while the engine starts is not "down", one miss later on
// is not either, and Restart engine (the app on a computer) brings it back.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, seedConsole } from "./fixtures/engine";

const BANNER = "The app's engine is not answering";

/** Moves the page's clock on in steps, letting each answer arrive before the next step. */
async function pass(page: Page, ms: number, step = 1600): Promise<void> {
  for (let t = 0; t < ms; t += step) {
    await page.clock.runFor(step);
    await page.waitForTimeout(30);
  }
}

/** The engine answers /api/version only while `state.up`; `state.misses` counts the ones it did not. */
async function engineThatCanStop(page: Page, state: { up: boolean; misses?: number }): Promise<void> {
  await mockEngine(page, (path) => {
    if (path !== "/api/version" || state.up) return undefined;
    state.misses = (state.misses ?? 0) + 1;
    return { status: 503, body: {} };
  });
}

test("while the engine starts (35 s), no answer is not shown as down; after that it is, and Check again clears it", async ({ page }) => {
  await page.clock.install();
  const state = { up: false };
  await seedConsole(page);
  await engineThatCanStop(page, state);
  await page.goto("/#/home");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  // Only the test moves the clock from here (a slow computer's own time added up to the 35 s), and
  // the time the page took to open counts too.
  await page.clock.pauseAt((await page.evaluate(() => Date.now())) + 500);
  await pass(page, 30_000 - (await page.evaluate(() => performance.now())), 500);
  await expect(page.getByText(BANNER)).toHaveCount(0);
  await pass(page, 9000);
  await expect(page.getByText(BANNER)).toBeVisible();
  // In a browser there is no engine to restart: only Check again.
  await expect(page.getByTestId("engine-restart")).toHaveCount(0);
  state.up = true;
  await page.getByText("Check again", { exact: true }).click();
  await expect(page.getByText(BANNER)).toHaveCount(0);
});

test("one missed answer after the engine was up is not down; two in a row are", async ({ page }) => {
  await page.clock.install();
  const state = { up: true, misses: 0 };
  await seedConsole(page);
  await engineThatCanStop(page, state);
  await page.goto("/#/home");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  // Only the test moves the clock from here: on a slow computer its own running added a second miss.
  await page.clock.pauseAt((await page.evaluate(() => Date.now())) + 1000);
  await pass(page, 3000);
  state.up = false;
  // The next regular check (10 s) misses once: still not shown. Small steps (well under the banner's
  // retry), and the engine is back right after that miss: one 10 s jump could also run the check
  // that confirms it. Other screens ask too, so a step may count more than one miss here.
  for (let t = 0; t < 12_000 && state.misses === 0; t += 250) await pass(page, 250, 250);
  expect(state.misses).toBeGreaterThan(0);
  state.up = true;
  await expect(page.getByText(BANNER)).toHaveCount(0);
  await pass(page, 3000);
  await expect(page.getByText(BANNER)).toHaveCount(0);
  // Gone for good: the miss is confirmed a moment later.
  state.up = false;
  await pass(page, 14_000);
  await expect(page.getByText(BANNER)).toBeVisible();
});

test("in the app on a computer, Restart engine asks the app to start it again", async ({ page }) => {
  await page.clock.install();
  const state = { up: false, restarts: 0 };
  await page.exposeFunction("__e2eEngineRestart", () => {
    state.restarts += 1;
    state.up = true;
  });
  // A stand-in for the desktop app's bridge: only the restart does something.
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    w.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback: () => 0,
      unregisterCallback: () => {},
      convertFileSrc: (p: string) => p,
      invoke: async (cmd: string) => {
        if (cmd === "engine_start_error") return "the engine exited before answering (exit status: 1):\ncannot listen on 127.0.0.1:19310";
        if (cmd === "engine_restart") await (w.__e2eEngineRestart as () => Promise<void>)();
        return null;
      },
    };
  });
  await seedConsole(page);
  await engineThatCanStop(page, state);
  await page.goto("/#/home");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await pass(page, 40_000);
  await expect(page.getByText(BANNER)).toBeVisible();
  // Why it did not start, in its own words.
  await expect(page.getByTestId("engine-start-error")).toContainText("cannot listen on 127.0.0.1:19310");
  await page.getByTestId("engine-restart").click();
  await expect(page.getByText(BANNER)).toHaveCount(0);
  expect(state.restarts).toBe(1);
});
