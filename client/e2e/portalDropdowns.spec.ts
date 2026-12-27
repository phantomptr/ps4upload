// A PlayStation Portal's system WebView closes the app as it opens a drop-down's own list: there the
// app shows a list of its own, and everywhere else the native one stays.
import { expect, test } from "@playwright/test";
import { mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

const agent = (device: string) =>
  `Mozilla/5.0 (Linux; Android 13; ${device}; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/109.0.5414.123 Safari/537.36`;

for (const [name, device, own] of [
  ["a PlayStation Portal", "Bengal for arm64 Build/7.3.0-20261002.r1-rel", true],
  ["another Android device", "Pixel Tablet Build/TQ3A.230805.001", false],
] as const) {
  test.describe(name, () => {
    test.use({ userAgent: agent(device), viewport: { width: 960, height: 540 }, hasTouch: true });

    test(own ? "gets the app's own list" : "keeps the native list", async ({ page }) => {
      const { errors } = watchErrors(page);
      await seedConsole(page);
      await mockEngine(page, () => undefined);
      await page.goto("/#/logs");
      const show = page.getByRole("combobox", { name: "Show" });
      await expect(show).toBeVisible();
      const before = await show.inputValue();
      const kept = await show.evaluate((el) =>
        el.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true })),
      );
      const sheet = page.getByRole("dialog");
      const list = sheet.getByRole("listbox");
      // Prevented: the WebView's own list never opens.
      expect(kept).toBe(!own);
      if (!own) return expect(list).toHaveCount(0);

      await expect(list).toBeVisible();
      await expect(sheet.getByRole("heading")).toHaveText("Show");
      await expect(list.getByRole("option", { selected: true })).toHaveCount(1);
      await list.getByRole("option", { selected: false }).last().click();
      await expect(list).toHaveCount(0);
      const picked = await show.inputValue();
      expect(picked).not.toBe(before);

      // A real tap and the buttons open it too; Escape leaves the choice as it was.
      await show.tap();
      await expect(list).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(list).toHaveCount(0);
      await show.press("Enter");
      await expect(list).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(list).toHaveCount(0);
      expect(await show.inputValue()).toBe(picked);

      // A drop-down inside its label is called by the label alone, not by its options too.
      await page.goto("/#/activity");
      const inLabel = page.locator("label select").first();
      await expect(inLabel).toBeVisible();
      const words = await inLabel.locator("option").allTextContents();
      await inLabel.tap();
      await expect(list).toBeVisible();
      const title = (await sheet.getByRole("heading").textContent()) ?? "";
      expect(title.length).toBeGreaterThan(0);
      expect(title).not.toContain(words.join(""));
      expect(errors).toEqual([]);
    });
  });
}
