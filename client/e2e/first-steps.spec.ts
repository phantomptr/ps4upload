// With no PS4 in the app yet, Home and Add a PS4 lead to the FAQ's first steps. No engine runs.
import { expect, test } from "@playwright/test";
import { mockEngine, watchErrors } from "./fixtures/engine";

for (const [width, height] of [[1280, 900], [320, 640]]) {
  test.describe(`at ${width} px`, () => {
    test.use({ viewport: { width, height } });

    for (const from of ["/home", "/connection"]) {
      test(`${from} links to the first steps`, async ({ page }) => {
        const { errors } = watchErrors(page);
        await mockEngine(page);
        await page.goto(`/#${from}`);
        // With no PS4 yet, Connection opens Add a PS4 by itself.
        if (from === "/connection") await expect(page.getByTestId("consoles-add")).toBeVisible();
        const link = page.getByTestId("first-steps-link").filter({ visible: true });
        await expect(link).toHaveText("New here? Read the first steps");
        await link.click();
        await expect(page).toHaveURL(/\/faq\?item=connect$/);
        // The answer itself is open, and nothing (the Add a PS4 sheet) lies over it.
        const step = page.getByText("Save backups:", { exact: false });
        await expect(step).toBeVisible();
        await expect(page.getByRole("dialog")).toHaveCount(0);
        await step.click({ trial: true });
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
        expect(errors).toEqual([]);
      });
    }
  });
}
