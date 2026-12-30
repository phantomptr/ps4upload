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
  const url = (await code).url();
  // Loaded and run, not only received: the same module the page asked for.
  await page.evaluate((u) => import(u).then(() => undefined), url);
  // Whether the loading step showed, not how long it took: a busy computer is slow without it too.
  const waited = await link.evaluate(
    (el) =>
      new Promise<boolean>((done) => {
        let loading = false;
        const look = () => {
          loading ||= !!document.querySelector('[data-testid="screen-loading"]');
          const there = [...document.querySelectorAll("h1")].some((h) => h.checkVisibility() && h.textContent === "Save Data");
          if (!there) return;
          seen.disconnect();
          done(loading);
        };
        const seen = new MutationObserver(look);
        seen.observe(document.body, { subtree: true, childList: true, attributes: true });
        (el as HTMLElement).click();
      }),
  );
  expect(waited).toBe(false);
});
