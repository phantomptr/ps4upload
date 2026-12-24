// On a phone the folder's path stays readable: with the free space beside it, "data" and "pkg" broke
// in half.
import { expect, test } from "@playwright/test";
import { mockEngine, seedConsole } from "./fixtures/engine";

for (const width of [360, 390, 1280])
  test(`a folder's name in the path stays on one line (${width}px)`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await seedConsole(page);
    await mockEngine(page, (path) => {
      if (path === "/api/ps4/fs/list") return { body: { path: "/data/pkg", entries: [], more: false } };
      if (path === "/api/ps4/fs/freespace") return { body: { free: 412e9, total: 862e9, usable: 402e9, reserve: 10e9 } };
      return undefined;
    });
    // (On a phone this page has no large title to wait for.)
    await page.goto("/#/files?path=%2Fdata%2Fpkg");
    const bar = page.getByRole("navigation", { name: "Location" });
    await expect(page.getByTestId("files-space")).toBeAttached();
    for (const name of ["data", "pkg"]) {
      const box = (await bar.getByRole("button", { name, exact: true }).boundingBox())!;
      expect(box.height, name).toBeLessThan(32);
    }
    await expect(page.getByTestId("files-space")).toBeVisible({ visible: width >= 640 });
  });
