// A page whose code is loaded already is shown at once: React.lazy alone kept every first visit
// waiting for some 330 ms (lib/lazyWithReload.ts).
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole } from "./fixtures/engine";

test("a page opens without the loading step once the pointer reached its link", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/home", "Home");
  const link = page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Save Data", exact: true });
  const code = page.waitForResponse((r) => /\/assets\/Saves-[^/]*\.js$/.test(r.url()));
  await link.hover();
  await code;
  await page.waitForTimeout(100);
  const took = await link.evaluate(
    (el) =>
      new Promise<number>((done) => {
        const t = performance.now();
        const look = () => {
          const there = [...document.querySelectorAll("h1")].some((h) => h.checkVisibility() && h.textContent === "Save Data");
          if (there) done(performance.now() - t);
          else requestAnimationFrame(look);
        };
        (el as HTMLElement).click();
        requestAnimationFrame(look);
      }),
  );
  // Far under the 300 ms React holds its fallback for, and with room for a busy computer.
  expect(took).toBeLessThan(250);
});
