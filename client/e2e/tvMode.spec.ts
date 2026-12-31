// TV mode in a real browser, against the made-up engine (fixtures/engine.ts): the big Remote Play
// button, the arrows between buttons, Esc back to TV home, and the full app one press away. No
// engine runs and no console is contacted.
import { expect, test } from "@playwright/test";
import { TEST_PS4, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

test("TV mode opens on a big Play button, the arrows move between buttons and Esc goes back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => window.localStorage.setItem("ps4upload.tv_mode.v1", "on"));
  // Play starts the stream at once; this one ends by itself, with nothing to show.
  let ended = {};
  await mockEngine(page, (path) =>
    path === "/api/ps4/rp/status"
      ? { body: { registered: true, nickname: "PS4-123", session: "idle", ...ended } }
      : path === "/api/ps4/rp/start"
        ? { body: { ok: true, width: 1280, height: 720, fps: 30 } }
        : undefined,
  );
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    ended = { code: "lost", error: "no packets for 10 s" };
    ws.send(JSON.stringify({ stage: "idle", error: "no packets for 10 s" }));
    void ws.close();
  });
  await page.goto("/");
  await expect(page.getByTestId("tv-home")).toBeVisible();
  await expect(page.getByTestId("tv-console-name")).toHaveText(TEST_PS4.name);
  const play = page.getByTestId("tv-play");
  await expect(play).toHaveText("Play");
  await expect(play).toBeFocused();
  // No sidebar in TV mode.
  await expect(page.getByRole("link", { name: "Console", exact: true })).toHaveCount(0);
  // Play settings, one press to the right; down to Join a Play Room, and up to Play.
  await page.keyboard.press("ArrowRight");
  await expect(page.getByTestId("tv-settings-open")).toBeFocused();
  // The picture's two choices are there, without the detailed settings.
  await page.keyboard.press("Enter");
  for (const id of ["rp-look-sharpest", "rp-look-plain"]) await expect(page.getByTestId("tv-settings").getByTestId(id)).toBeVisible();
  await expect(page.getByTestId("rp-picture-enhance")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("tv-settings-open")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByTestId("tv-join-go")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(play).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Play", exact: true })).toBeVisible();
  await expect(page.getByTestId("tv-back-home")).toBeVisible();
  await expect(page.getByTestId("rp-stream-ended-start")).toBeVisible();
  await expect.poll(() => page.evaluate(() => !!document.fullscreenElement)).toBe(false);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("tv-home")).toBeVisible();
  // Full app: the sidebar again, with a bar back to TV mode.
  await page.getByTestId("tv-full-app").click();
  await expect(page.getByRole("heading", { level: 1, name: "Home", exact: true })).toBeVisible();
  await page.getByTestId("tv-return").click();
  await expect(page.getByTestId("tv-home")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Settings turns TV mode on", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/#/settings");
  const toggle = page.getByTestId("settings-tv-mode");
  await expect(toggle).not.toBeChecked();
  // A click, not check(): turning it on goes straight to TV home, so the switch is gone before
  // check() could see it checked (it then waits for it until the test times out).
  await toggle.click();
  await expect(page.getByTestId("tv-home")).toBeVisible();
  expect(await page.evaluate(() => window.localStorage.getItem("ps4upload.tv_mode.v1"))).toBe("on");
  expect(errors).toEqual([]);
});
