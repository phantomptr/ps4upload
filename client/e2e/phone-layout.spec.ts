// The app on a phone: nothing scrolls sideways, what a finger presses is big enough, and long
// translations (German, Russian and others, with a wide font as on Linux and some Android phones) are not
// cut. Against the made-up engine (fixtures/engine.ts); no console is contacted.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

test.use({ viewport: { width: 360, height: 800 }, hasTouch: true, isMobile: true });

/** A wide font: the app's own font stack falls to whatever the system has. */
const WIDE_FONT = "*{font-family:Verdana,'DejaVu Sans',sans-serif!important}";

/** The screens a phone reaches most. */
const SCREENS = ["/home", "/games", "/files", "/install", "/connection", "/connection?tab=health", "/volumes", "/faq", "/settings", "/more"];

async function start(page: Page, lang = "en") {
  await page.addInitScript((lang) => window.localStorage.setItem("ps4upload.lang", lang), lang);
  await seedConsole(page);
  await mockEngine(page);
}

/** The screen on show. Kept screens are hidden (layout/KeptScreens); React updates a hidden one
 *  when it is idle, so its attributes can lag for a moment: the visible one is the one on show. */
const shown = (page: Page): Locator => page.locator("[data-scroll-root]:visible");

async function sidewaysOverflow(page: Page): Promise<number> {
  return page.evaluate(() => {
    const root = [...document.querySelectorAll<HTMLElement>("[data-scroll-root]")].find((el) => el.offsetParent !== null);
    const doc = document.documentElement.scrollWidth - window.innerWidth;
    const screen = root ? root.scrollWidth - root.clientWidth : 0;
    return Math.max(doc, screen);
  });
}

/** Texts inside `scope` that are cut (wider or taller than their box), by their words. */
async function cutLabels(scope: Locator): Promise<string[]> {
  return scope.evaluateAll((els) =>
    els
      .filter((el) => (el as HTMLElement).offsetParent !== null)
      .filter((el) => el.scrollWidth > el.clientWidth + 1)
      .map((el) => el.textContent ?? ""),
  );
}

test("no screen scrolls sideways on a phone", async ({ page }) => {
  const { errors } = watchErrors(page);
  await start(page);
  for (const route of SCREENS) {
    await page.goto(`/#${route}`);
    // The screen on show (Files keeps its title for screen readers only on a phone).
    await expect(shown(page), route).toHaveAttribute("data-screen", route.split("?")[0]);
    await expect(shown(page).locator("h1, h2, h3").first(), route).toBeAttached();
    await page.waitForLoadState("networkidle");
    expect(await sidewaysOverflow(page), route).toBeLessThanOrEqual(0);
  }
  expect(errors).toEqual([]);
});

test("what a finger presses is big enough: the bottom bar, the top bar and tabs", async ({ page }) => {
  await start(page);
  await page.goto("/#/faq");
  await expect(shown(page).getByRole("heading", { level: 1, name: "Help" })).toBeVisible();
  const small: string[] = [];
  const check = async (what: Locator, minW: number, minH: number) => {
    const all = await what.all();
    expect(all.length, String(what)).toBeGreaterThan(0);
    for (const el of all) {
      if (!(await el.isVisible())) continue;
      const box = (await el.boundingBox())!;
      if (box.width < minW || box.height < minH) {
        small.push(`${(await el.getAttribute("aria-label")) ?? (await el.textContent())?.trim()} ${Math.round(box.width)}x${Math.round(box.height)}`);
      }
    }
  };
  // The bottom bar's screens.
  await check(page.locator("[data-bottom-nav] a"), 44, 44);
  // Help's tabs.
  await check(shown(page).getByRole("tab"), 44, 32);
  // The phone's top bar: refresh, notifications, the console tabs and Add.
  await check(page.locator("[data-top-bar] button:visible"), 36, 36);
  expect(small).toEqual([]);
});

for (const lang of ["de", "ru", "hu", "pl", "fr"]) {
  test(`long ${lang} labels fit: the bottom bar, Help's and Connection's tabs`, async ({ page }) => {
    await start(page, lang);
    for (const wide of [false, true]) {
      await page.goto("/#/faq");
      if (wide) await page.addStyleTag({ content: WIDE_FONT });
      await expect(shown(page).getByRole("tab").first()).toBeVisible();
      expect(await cutLabels(shown(page).getByRole("tab")), `Help tabs${wide ? " (wide font)" : ""}`).toEqual([]);
      // The bottom bar shrinks its words to fit rather than cutting them.
      expect(await cutLabels(page.locator("[data-bottom-nav] a span:not([aria-hidden])")), `bottom bar${wide ? " (wide font)" : ""}`).toEqual([]);
      await page.goto("/#/connection");
      if (wide) await page.addStyleTag({ content: WIDE_FONT });
      await expect(shown(page).getByRole("tab").first()).toBeVisible();
      expect(await cutLabels(shown(page).getByRole("tab")), `Connection tabs${wide ? " (wide font)" : ""}`).toEqual([]);
      expect(await sidewaysOverflow(page)).toBeLessThanOrEqual(0);
    }
  });
}

test("a dialog's buttons are not under the bottom bar", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/fs/list"
      ? { body: { path: "/data", entries: [{ name: "note.txt", kind: "file", size: 5, mtime: 1700000000, mode: 438 }], more: false, total_scanned: 1 } }
      : undefined,
  );
  await page.goto("/#/files?path=%2Fdata");
  const bar = page.locator("[data-bottom-nav]");
  await expect(bar).toBeVisible();
  await page.getByRole("button", { name: "More for note.txt" }).click();
  await page.getByRole("menuitem", { name: "Delete", exact: true }).click();
  const cancel = page.getByRole("alertdialog").getByRole("button", { name: "Cancel" });
  await expect(cancel).toBeVisible();
  await expect(bar).toBeHidden();
  await cancel.click();
  await expect(bar).toBeVisible();
  expect(errors).toEqual([]);
});
