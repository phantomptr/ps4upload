// The release key (screens/Play/useKbmRelease.ts, lib/kbmShortcuts.ts): while the stream has the
// keyboard and mouse, a chip says which key gives them back; Ctrl+Alt pressed and let go alone
// lets go of every button held on the PS4, ends the mouse capture and gives the keys back to the
// app; it can be changed in Settings › Controls › Shortcuts.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";
import { streaming } from "./fixtures/rooms";

/** The stream's socket, keeping the buttons of every pad report the page sends. */
async function padSocket(page: Page): Promise<number[]> {
  const pads: number[] = [];
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    ws.onMessage((m) => {
      if (typeof m !== "string" && m.length === 20 && m[0] === 0x50) pads.push(m.readUInt32LE(1));
    });
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
  return pads;
}

/** Ctrl+Alt pressed and let go with nothing in between. */
async function chord(page: Page) {
  await page.keyboard.down("Control");
  await page.keyboard.down("Alt");
  await page.keyboard.up("Alt");
  await page.keyboard.up("Control");
}

const stageHasKeys = (page: Page) =>
  page.evaluate(() => !!document.querySelector('[data-testid="rp-stage"]')?.contains(document.activeElement));

test("the release key: shown while playing, gives the keyboard and mouse back, can be changed", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (p) => streaming(p));
  const pads = await padSocket(page);
  await openScreen(page, "/play", "Play");
  await page.getByRole("button", { name: "Show it here" }).click();
  const stage = page.getByTestId("rp-stage");
  await expect(stage).toBeVisible();

  // A click on the picture gives it the keyboard and mouse: the first time, a card says how to
  // get them back.
  await stage.click({ position: { x: 40, y: 200 } });
  const card = page.getByTestId("rp-kbm-card");
  await expect(card).toBeVisible();
  await expect(card).toContainText("Your keyboard & mouse now control the PS4. Press Ctrl+Alt to get them back.");
  await card.getByTestId("rp-kbm-card-ok").click();
  await expect(card).toBeHidden();
  const chip = page.getByTestId("rp-kbm-chip");
  await expect(chip).toHaveText("Ctrl+Alt to release");
  await expect(chip).toHaveAttribute("aria-label", "Press Ctrl+Alt to release the keyboard & mouse");
  expect(await stageHasKeys(page)).toBe(true);

  // Enter is ✕ on the PS4; held through the chord, the chord lets go of it.
  await page.keyboard.down("Enter");
  await expect.poll(() => (pads.at(-1) ?? 0) & 1).toBe(1);
  await chord(page);
  await expect.poll(() => pads.at(-1)).toBe(0);
  await page.keyboard.up("Enter");
  await expect(chip).toHaveCount(0);
  expect(await stageHasKeys(page)).toBe(false);
  expect(await page.evaluate(() => document.pointerLockElement)).toBeNull();
  expect(await stage.getAttribute("data-mouse-grab")).toBeNull();

  // Released: keys are this computer's again. Enter presses nothing on the PS4, and the app's
  // own shortcut (the command palette) works.
  const sent = pads.length;
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+KeyK");
  await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
  expect(pads.slice(sent).some((b) => b & 1)).toBe(false);
  await page.keyboard.press("Escape");

  // Ctrl+Alt with another key between is not the release: it stays with the stream.
  await stage.click({ position: { x: 40, y: 200 } });
  await expect(chip).toBeVisible();
  await expect(card).toHaveCount(0); // the first card only once
  await page.keyboard.press("Control+Alt+KeyD");
  await expect(chip).toBeVisible();
  expect(await stageHasKeys(page)).toBe(true);

  // Settings › Controls › Shortcuts: F8 instead; a lone letter is refused with the reason.
  await stage.hover();
  await page.getByTestId("rp-settings-button").click();
  const drawer = page.getByTestId("rp-settings");
  await drawer.getByRole("tab", { name: "Controls" }).click();
  const release = drawer.getByTestId("rp-sc-release");
  await expect(release.getByTestId("rp-sc-release-keys")).toHaveText("CtrlAlt");
  await expect(release.getByTestId("rp-sc-release-reset")).toBeDisabled();
  await release.getByTestId("rp-sc-release-change").click();
  await expect(release.getByTestId("rp-sc-release-listening")).toHaveText("Press the keys… (Esc cancels)");
  await page.keyboard.press("KeyQ");
  await expect(release.getByTestId("rp-sc-release-problem")).toHaveText(
    "A key alone would type in games. Add Ctrl, Alt or another modifier.",
  );
  await release.getByTestId("rp-sc-release-change").click();
  await page.keyboard.press("F8");
  await expect(release.getByTestId("rp-sc-release-keys")).toHaveText("F8");
  expect(
    await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.rp_kbm_keys.v1") ?? "{}").release),
  ).toEqual({ ctrl: false, alt: false, shift: false, meta: false, code: "F8" });
  await drawer.getByTestId("rp-settings-close").click();

  // The old chord no longer releases; F8 does, and the chip says so.
  await stage.click({ position: { x: 40, y: 200 } });
  await expect(chip).toHaveText("F8 to release");
  await chord(page);
  await expect(chip).toBeVisible();
  await page.keyboard.press("F8");
  await expect(chip).toHaveCount(0);
  expect(await stageHasKeys(page)).toBe(false);

  // The chip can be hidden; Reset brings Ctrl+Alt back.
  await stage.hover();
  await page.getByTestId("rp-settings-button").click();
  await drawer.getByRole("tab", { name: "Controls" }).click();
  await drawer.getByTestId("rp-sc-chip").uncheck();
  await release.getByTestId("rp-sc-release-reset").click();
  await expect(release.getByTestId("rp-sc-release-keys")).toHaveText("CtrlAlt");
  await drawer.getByTestId("rp-settings-close").click();
  await stage.click({ position: { x: 40, y: 200 } });
  expect(await stageHasKeys(page)).toBe(true);
  await expect(chip).toHaveCount(0);
  await chord(page);
  await expect.poll(() => stageHasKeys(page)).toBe(false);
  expect(errors).toEqual([]);
});
