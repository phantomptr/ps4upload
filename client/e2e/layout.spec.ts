import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";

for (const theme of ["dark", "light"] as const) {
  test(`the desktop sidebar and phone More can open Settings in ${theme} mode`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1366, height: 900 });
    await page.addInitScript((theme) => {
      localStorage.setItem("ps4upload.settings.v1", JSON.stringify({ theme }));
    }, theme);
    await seedConsole(page);
    await mockEngine(page);
    await openScreen(page, "/", "Home");

    const nav = page.getByRole("navigation", { name: "Main" });
    await nav.getByRole("link", { name: "Settings", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Settings", level: 1 })).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath(`desktop-${theme}.png`), animations: "disabled" });

    await page.setViewportSize({ width: 390, height: 844 });
    await nav.getByRole("link", { name: "More", exact: true }).click();
    await expect(page.getByRole("heading", { name: "More", level: 1 })).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath(`phone-${theme}.png`), animations: "disabled" });
    await page.getByRole("searchbox", { name: "Search screens" }).fill("Settings");
    await page.getByRole("main").getByRole("link", { name: "Settings", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Settings", level: 1 })).toBeVisible();
  });
}

for (const viewport of [{ width: 1366, height: 900 }, { width: 390, height: 844 }]) {
  test(`capture cards and previews keep their corners at ${viewport.width}px`, async ({ page }) => {
    await page.setViewportSize(viewport);
    await seedConsole(page);
    await mockEngine(page);
    await openScreen(page, "/captures", "Screenshots & clips");

    await page.getByRole("button", { name: "Video clips" }).click();
    const open = page.getByRole("button", { name: "Open clip.mp4" });
    const card = page.getByRole("listitem").filter({ has: open });
    await expect(card).toHaveCSS("border-radius", "14px");
    await open.click();
    const preview = page.getByTestId("capture-viewer").locator("div:has(> video)");
    await expect(preview).toHaveCSS("border-radius", "14px");
  });
}
