// Save Data on a phone: how much of the screen one save takes, and the windows Restore… opens stay
// inside the screen in every language. Against the made-up engine; no PS4 is contacted.
import { readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { mockEngine, seedConsole } from "./fixtures/engine";

/** A wide font: the app's own font stack falls to whatever the system has. */
const WIDE_FONT = "*{font-family:Verdana,'DejaVu Sans',sans-serif!important}";
const LANGS = readdirSync(fileURLToPath(new URL("../src/i18n/locales", import.meta.url))).map((f) => f.replace(/\.ts$/, ""));
const NAMES: Record<string, string> = {
  CUSA07211: "Game One",
  CUSA00002: "A Very Long Game Name That Goes On And On: Definitive Director's Cut Edition",
  CUSA01760: "Another Game: Scholar of the First Sin",
};
const ANN = 0x10000001;

async function openSaves(page: Page, lang: string) {
  await seedConsole(page);
  await page.addInitScript((l) => window.localStorage.setItem("ps4upload.lang", l), lang);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") {
      const save = (user: string, id: string) => ({ user, title_id: id, size: 1_572_864, saves: [{ name: "SAVE0", size: 1_572_864, mtime: 1_761_800_000, complete: true }] });
      return { body: { titles: [...Object.keys(NAMES).map((id) => save("10000001", id)), save("10000002", "CUSA07211")] } };
    }
    if (path === "/api/ps4/games") return { body: { games: Object.entries(NAMES).map(([title_id, name]) => ({ title_id, name, version: "01.00", kind: "game", size: 1 })) } };
    if (path === "/api/ps4/users") return { body: { users: [1, 2].map((slot) => ({ slot, user_id: ANN + slot - 1, name: ["Ann", "Ben"][slot - 1], state: {}, activated: true })) } };
    if (path === "/api/ps4/saves/backups") {
      const b = (n: number) => ({ title_id: "CUSA07211", folder: `/backups/CUSA07211/2026120${n}-100000`, created: `2026120${n}-100000`, auto: n > 1, console: "192.0.2.11", users: ["10000001"], files: 2, bytes: 2e6 });
      return { body: { dir: "/backups", backups: [b(3), b(2), b(1)] } };
    }
    return undefined;
  });
  await page.goto("/#/saves");
  await page.addStyleTag({ content: WIDE_FONT });
  await expect(page.getByTestId("save-row")).toHaveCount(3, { timeout: 30_000 });
  await expect(page.getByTestId("save-backed-up")).toHaveCount(3);
}

/** The buttons of `box` that stick out of it, by their words. */
async function stickingOut(box: Locator): Promise<string[]> {
  return box.evaluate((el) => {
    const b = el.getBoundingClientRect();
    return [...el.querySelectorAll("button")]
      .filter((x) => x.getBoundingClientRect().left < b.left - 0.5 || x.getBoundingClientRect().right > b.right + 0.5)
      .map((x) => x.textContent || x.getAttribute("aria-label") || "");
  });
}

test.describe("on a phone", () => {
  test.use({ viewport: { width: 360, height: 800 }, isMobile: true, hasTouch: true });

  for (const lang of LANGS) {
    test(`a save is a low row, and Restore's buttons stay in their window (${lang})`, async ({ page }) => {
      await openSaves(page, lang);
      for (const row of await page.getByTestId("save-row").all()) {
        // Up to 260 px before; 175 here for most languages, 193 where the details take one line more.
        expect((await row.boundingBox())!.height).toBeLessThanOrEqual(196);
        const tops = await row.locator("[data-save-actions] button").evaluateAll((l) => l.map((b) => Math.round(b.getBoundingClientRect().top)));
        expect(tops).toHaveLength(3);
        expect(new Set(tops).size).toBe(1);
        expect(await stickingOut(row)).toEqual([]);
      }
      // The name starts at its icon's side, cut at its end or not.
      const beside = await page.getByTestId("save-row").first().evaluate((el) => {
        const [icon, name] = [el.querySelector("img, span[aria-hidden]")!, el.querySelector("p")!];
        const text = document.createRange();
        text.selectNodeContents(name);
        const [i, t] = [icon.getBoundingClientRect(), text.getBoundingClientRect()];
        return document.documentElement.dir === "rtl" ? i.left - t.right : t.left - i.right;
      });
      expect(beside).toBeGreaterThan(0);
      expect(beside).toBeLessThan(24);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
      await page.getByTestId("save-row").first().locator("[data-save-actions] button").nth(1).tap();
      const dialog = page.getByRole("dialog");
      await expect(dialog.locator("li")).toHaveCount(3);
      expect(await stickingOut(dialog)).toEqual([]);
      for (const li of await dialog.locator("li").all()) expect(await stickingOut(li)).toEqual([]);
      await dialog.locator("li").first().getByRole("button").last().tap();
      await expect(dialog.locator("form")).toBeVisible();
      expect(await stickingOut(dialog.locator("form"))).toEqual([]);
    });
  }
});
