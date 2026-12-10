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

test("a narrow window with the sidebar open still shows file names, and a full row of PS4 tabs fades at its end", async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 800 });
  await page.addInitScript(() => {
    localStorage.setItem("ps4upload.sidebar.collapsed.v1", "0");
    localStorage.setItem(
      "ps4upload.consoles.v1",
      JSON.stringify({
        consoles: [1, 2, 3, 4].map((n) => ({ addr: `192.0.2.1${n}`, name: `Living room number ${n}` })),
        selected: "192.0.2.11",
      }),
    );
  });
  await mockEngine(page, (path) =>
    path === "/api/ps4/fs/list"
      ? { body: { path: "/data", entries: [{ name: "Neon Drift.pkg", kind: "file", size: 5e9, mtime: 1700000000, mode: 438 }], more: false, total_scanned: 1 } }
      : undefined,
  );
  await openScreen(page, "/files?path=%2Fdata", "Files");
  const name = page.getByText("Neon Drift.pkg", { exact: true });
  await expect(name).toBeVisible();
  expect((await name.boundingBox())!.width).toBeGreaterThan(90);
  // The tabs do not all fit beside the buttons: the strip fades where it is cut.
  const strip = page.locator("[data-top-row] [data-console-strip]");
  await expect.poll(() => strip.evaluate((el) => parseFloat(getComputedStyle(el).getPropertyValue("--fade-end")))).toBeGreaterThan(0);
});

test("white words on the accent keep the dark fill in the dark theme (the skip link)", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/home", "Home");
  // #0a72e8, not the pale blue the theme uses for words and icons.
  await expect(page.locator(".skip-link")).toHaveCSS("background-image", /rgb\(10, 114, 232\)/);
});

test("Home says Checking while the PS4 has not answered yet, not that it needs setting up", async ({ page }) => {
  await seedConsole(page);
  let release: () => void = () => undefined;
  const held = new Promise<void>((r) => (release = r));
  await mockEngine(page);
  await page.route("**/api/ps4/status*", async (route) => {
    await held;
    await route.fallback();
  });
  await openScreen(page, "/home", "Home");
  const card = page.getByTestId("home-console");
  await expect(card.getByText("Checking…")).toBeVisible();
  await expect(card.getByText("Connect a PS4 to get started")).toHaveCount(0);
  release();
  await expect(card.getByText("Your PS4 is ready")).toBeVisible();
});
