// In a browser the browser itself downloads a capture, onto the device it runs on. A dozen asked for
// in the same moment lost some: a browser drops downloads that start together.
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";

const SHOTS = Array.from({ length: 14 }, (_, i) => ({
  path: `/user/av_contents/photo/Game/shot-${i}.jpg`,
  name: `shot-${i}.jpg`,
  kind: "photo",
  game: "Game",
  size: 1000,
  mtime: 1767225600 - i,
  deletable: true,
  location: "internal",
}));

test("every capture picked reaches the browser's downloads", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/captures" ? { body: { items: SHOTS, truncated: false } } : undefined));
  await page.route((u) => u.pathname === "/api/ps4/captures/file", (r) => {
    const name = new URL(r.request().url()).searchParams.get("path")!.split("/").pop();
    return r.fulfill({ contentType: "image/jpeg", headers: { "content-disposition": `attachment; filename="${name}"` }, body: "x" });
  });
  await openScreen(page, "/captures", "Screenshots & Clips");
  const names: string[] = [];
  page.on("download", (d) => names.push(d.suggestedFilename()));
  await page.getByRole("button", { name: "Select all" }).click();
  await page.getByRole("button", { name: /^Download .*14/ }).click();
  await expect.poll(() => names.length, { timeout: 30_000 }).toBe(14);
  expect(new Set(names).size).toBe(14);
  await expect(page.getByText("Handed to your browser: 14. Find them in the browser's downloads.")).toBeVisible();
});
