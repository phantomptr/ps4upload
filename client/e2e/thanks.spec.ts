// The thank-you to the supporters in a real browser: a star for each, their names in turn.
import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { mockEngine, openScreen, watchErrors } from "./fixtures/engine";

const LIST = JSON.parse(readFileSync(new URL("../src/data/supporters.json", import.meta.url), "utf8")) as { names: string[]; anonymous: number };
const shot = (name: string) => ({ path: `${process.env.SHOTS}/${name}.png`, fullPage: true });

test("everyone who supports is a star in the heart, and pointing at a name lights its star", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, () => undefined);
  await openScreen(page, "/thanks", "Thank you");
  await expect(page.getByTestId("thanks-names").getByRole("listitem")).toHaveCount(LIST.names.length);
  const heart = page.getByTestId("thanks-heart");
  await expect(heart.locator(".star")).toHaveCount(LIST.names.length + LIST.anonymous);
  await expect(heart).toContainText(`${LIST.names.length} supporters`);
  // Tailwind's own reset must not win over the page's styles in the finished build.
  const off = await heart.evaluate((el) => {
    const [a, b] = [el.getBoundingClientRect(), el.closest(".thanks-sky")!.getBoundingClientRect()];
    return Math.abs(a.left + a.width / 2 - (b.left + b.width / 2));
  });
  expect(off).toBeLessThan(2);
  if (process.env.SHOTS) {
    await page.waitForTimeout(2200);
    await page.screenshot({ path: `${process.env.SHOTS}/thanks-dark.png` });
  }
  await page.getByText(LIST.names[4], { exact: true }).last().hover();
  await expect(heart).toContainText(LIST.names[4]);
  await expect(heart.locator(".lit")).toHaveClass(/on/);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/thanks-hover.png` });
  expect(errors).toEqual([]);
});

test("without motion nothing changes by itself", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await mockEngine(page, () => undefined);
  await openScreen(page, "/thanks", "Thank you");
  const heart = page.getByTestId("thanks-heart");
  await expect(heart).toHaveClass(/is-still/);
  await page.waitForTimeout(4000);
  await expect(heart.locator(".lit")).not.toHaveClass(/on/);
  await expect(heart).toContainText(`${LIST.names.length} supporters`);
});

test("the page fits a phone", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockEngine(page, () => undefined);
  await openScreen(page, "/thanks", "Thank you");
  await expect(page.getByTestId("thanks-heart")).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  if (process.env.SHOTS) {
    await page.waitForTimeout(4200);
    await page.screenshot(shot("thanks-phone"));
  }
});

test("its heart is red and filled in the menus, on the open page too", async ({ page }) => {
  await mockEngine(page, () => undefined);
  await openScreen(page, "/thanks", "Thank you");
  const red = (el: Element) => {
    const s = getComputedStyle(el);
    const probe = document.body.appendChild(document.createElement("i"));
    probe.style.color = "var(--color-bad)";
    const want = getComputedStyle(probe).color;
    probe.remove();
    return s.color === want && s.fill === want;
  };
  const heart = page.locator('a[href$="/thanks"] .lucide-heart').first();
  expect(await heart.evaluate(red)).toBe(true);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/heart-sidebar.png` });
  await page.setViewportSize({ width: 390, height: 800 });
  await openScreen(page, "/more", "More");
  const inMore = page.locator('main a[href$="/thanks"] .lucide-heart');
  await expect(inMore).toHaveCount(1);
  expect(await inMore.evaluate(red)).toBe(true);
  if (process.env.SHOTS) {
    await inMore.scrollIntoViewIfNeeded();
    await page.screenshot({ path: `${process.env.SHOTS}/heart-more.png` });
  }
});
