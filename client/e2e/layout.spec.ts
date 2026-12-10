import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, VERSION } from "./fixtures/engine";

for (const theme of ["dark", "light"] as const) {
  test(`the desktop sidebar and phone More can open Settings in ${theme} mode`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1366, height: 900 });
    await page.addInitScript((theme) => {
      localStorage.setItem("ps4upload.settings.v1", JSON.stringify({ theme }));
    }, theme);
    await seedConsole(page);
    await mockEngine(page);
    await openScreen(page, "/", "Home");

    const brand = page.getByRole("link", { name: `PS4Upload Version ${VERSION}` });
    await expect(brand.getByText(`v${VERSION}`, { exact: true })).toBeVisible();
    await expect(brand).toHaveAttribute("href", /\/faq\?tab=about$/);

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
    await expect(card).toHaveCSS("border-radius", "15.75px");
    await open.click();
    const preview = page.getByTestId("capture-viewer").locator("div:has(> video)");
    await expect(preview).toHaveCSS("border-radius", "15.75px");
  });
}

test("More leads to update status and refreshes the stable Docker instructions", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await seedConsole(page);
  let refreshed = false;
  await mockEngine(page, (path, request) => {
    if (path !== "/api/update/check") return undefined;
    const { searchParams } = new URL(request.url());
    expect(searchParams.get("channel")).toBe("stable");
    refreshed ||= searchParams.get("refresh") === "1";
    return { body: { current: "0.0.3", latest: refreshed ? "0.0.4" : "0.0.3", newer: refreshed, prerelease: false } };
  });
  await openScreen(page, "/more", "More");
  await page.getByRole("searchbox", { name: "Search screens" }).fill("update");
  await page.getByRole("main").getByRole("link", { name: "Updates", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Updates", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Check for updates" }).click();
  await expect(page.getByText("docker compose pull", { exact: false })).toBeVisible();
  await expect(page.getByRole("status").filter({ hasText: "0.0.4" })).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("phone-updates.png"), animations: "disabled" });
});

test("manual update checks still work with automatic checks turned off", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("ps4upload.update.autoCheck", "0"));
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/settings", "Settings");

  const automatic = page.getByRole("checkbox", { name: "Check for updates automatically" });
  await expect(automatic).not.toBeChecked();
  expect(asked.filter((path) => path === "/api/update/check")).toHaveLength(0);

  const check = page.getByRole("button", { name: "Check for updates", exact: true });
  await Promise.all([
    page.waitForResponse((response) => response.url().includes("/api/update/check?channel=stable&refresh=1")),
    check.click(),
  ]);
  expect(asked.filter((path) => path === "/api/update/check")).toHaveLength(1);
});
