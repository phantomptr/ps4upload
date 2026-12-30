// Bug Report in a real browser, against the made-up engine (fixtures/engine.ts): what goes in a
// report, what the engine is asked for, the pictures, and a report that could not be made. No
// engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

/** A 1×1 PNG. */
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);

const READY = { body: { path: "/tmp/reports/ps4upload-report-1.zip", name: "ps4upload-report-1.zip", bytes: 20480 } };

test("with no PS4 the report has the app's logs only", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/bug-report", "Bug Report");
  await expect(page.getByText("No PS4 added: the report has the app's logs only.")).toBeVisible();
  const parts = page.getByTestId("bug-included");
  await expect(parts).toContainText("App log");
  await expect(parts).toContainText("Engine log");
  await expect(parts).not.toContainText("PS4 helper logs");
  expect(errors).toEqual([]);
});

test("Create report sends what was written, the PS4 and what was being done, then shows the file", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/bugreport") {
      sent = bodyOf(req);
      return READY;
    }
    return undefined;
  });
  await openScreen(page, "/bug-report", "Bug Report");
  await expect(page.getByText("The report includes logs from Living room if it answers.")).toBeVisible();
  const doing = page.getByTestId("bug-doing");
  await doing.getByRole("button", { name: "Installing" }).click();
  await expect(doing.getByRole("button", { name: "Installing" })).toHaveAttribute("aria-pressed", "true");
  await page.getByLabel("What happened?").fill("The install stopped at 40%");
  await page.getByRole("button", { name: "Create report" }).click();
  await expect(page.getByText("Report ready")).toBeVisible();
  await expect(page.getByText("ps4upload-report-1.zip", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Open GitHub issues" })).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10" });
  // The app's own version and the device it runs on go along: the engine knows neither.
  expect(String(sent!.app_version)).toMatch(/^\d+\.\d+\.\d+/);
  expect(String(sent!.device)).toMatch(/^page in a browser \| Mozilla\/5\.0 .* \| controllers: /);
  expect(String(sent!.what_happened)).toContain("Installing");
  expect(String(sent!.what_happened)).toContain("The install stopped at 40%");
  expect(Array.isArray(sent!.app_log)).toBe(true);
  // Once made, the draft goes.
  await expect(page.getByLabel("What happened?")).toHaveValue("");
  expect(errors).toEqual([]);
});

test("in a browser the report is on the engine's computer: Download fetches it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => (path === "/api/bugreport" ? READY : undefined));
  await openScreen(page, "/bug-report", "Bug Report");
  await page.getByRole("button", { name: "Create report" }).click();
  await expect(page.getByText("Report ready")).toBeVisible();
  // No file manager to show it in, and nothing to share with: one way to get it.
  await expect(page.getByRole("button", { name: "Show in folder" })).toHaveCount(0);
  await expect(page.getByTestId("bug-report-share")).toHaveCount(0);
  const download = page.waitForEvent("download");
  await page.getByTestId("bug-report-download").click();
  const got = await download;
  expect(got.suggestedFilename()).toBe("ps4upload-report-1.zip");
  // From the engine, by the report's own name.
  const from = new URL(got.url());
  expect(from.pathname).toBe("/api/bugreport/file");
  expect(from.searchParams.get("name")).toBe("ps4upload-report-1.zip");
  expect(errors).toEqual([]);
});

test("the draft is cleared with Clear", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/bug-report", "Bug Report");
  await page.getByLabel("What happened?").fill("Something odd");
  await expect(page.getByText("Saved as you type.")).toBeVisible();
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(page.getByLabel("What happened?")).toHaveValue("");
  await page.reload();
  await expect(page.getByLabel("What happened?")).toHaveValue("");
  expect(errors).toEqual([]);
});

test("a picture is added, counted in the report, sent with it, and can be removed", async ({ page }) => {
  const { errors } = watchErrors(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/bugreport") {
      sent = bodyOf(req);
      return READY;
    }
    return undefined;
  });
  await openScreen(page, "/bug-report", "Bug Report");
  const input = page.locator('input[type="file"]');
  await input.setInputFiles({ name: "shot.png", mimeType: "image/png", buffer: PNG });
  await expect(page.getByTestId("bug-shots").getByRole("img", { name: "shot.png" })).toBeVisible();
  await expect(page.getByTestId("bug-included")).toContainText("1 pictures");
  await page.getByRole("button", { name: "Remove shot.png" }).click();
  await expect(page.getByTestId("bug-shots")).toHaveCount(0);
  await input.setInputFiles({ name: "again.png", mimeType: "image/png", buffer: PNG });
  await page.getByRole("button", { name: "Create report" }).click();
  await expect(page.getByText("Report ready")).toBeVisible();
  expect((sent!.screenshots as { name: string }[])[0]).toMatchObject({ name: "again.png" });
  expect(errors).toEqual([]);
});

test("a file that is not a picture is refused", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/bug-report", "Bug Report");
  await page.locator('input[type="file"]').setInputFiles({ name: "notes.txt", mimeType: "text/plain", buffer: Buffer.from("hi") });
  await expect(page.getByRole("alert")).toHaveText("notes.txt is not a picture (PNG, JPEG, WebP or GIF).");
  await expect(page.getByTestId("bug-shots")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a report that could not be made is shown in plain words, and the draft stays", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await mockEngine(page, (path) => (path === "/api/bugreport" ? INTERNAL : undefined));
  await openScreen(page, "/bug-report", "Bug Report");
  await page.getByLabel("What happened?").fill("Keep me");
  await page.getByRole("button", { name: "Create report" }).click();
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  await expect(page.getByText("Report ready")).toHaveCount(0);
  await expect(page.getByLabel("What happened?")).toHaveValue("Keep me");
  expect(errors).toEqual([]);
});

// On a PlayStation Portal the keyboard came up as the page opened. Nothing in the page asks for it;
// a field the device puts the cursor in by itself gives it back, and a touch still types.
for (const touch of [true, false]) {
  test.describe(touch ? "a touch screen" : "a computer", () => {
    test.use({ viewport: { width: 960, height: 540 }, hasTouch: touch, isMobile: touch });

    test(touch ? "Bug Report opens without the keyboard" : "Bug Report leaves the cursor alone", async ({ page }) => {
      await mockEngine(page);
      // The device's part: the first text field takes the cursor as soon as it is there.
      await page.addInitScript(() => {
        const seen = new MutationObserver(() => {
          const el = document.querySelector<HTMLElement>("main textarea");
          if (!el) return;
          seen.disconnect();
          setTimeout(() => {
            el.focus();
            document.documentElement.dataset.tried = "1";
          }, 200);
        });
        seen.observe(document, { childList: true, subtree: true });
      });
      await openScreen(page, "/bug-report", "Bug Report");
      await expect(page.locator("html[data-tried]")).toHaveCount(1);
      const what = page.getByLabel("What happened?");
      if (!touch) return expect(what).toBeFocused();
      await expect(what).not.toBeFocused();
      await what.tap();
      await expect(what).toBeFocused();
      await page.keyboard.type("It froze");
      await expect(what).toHaveValue("It froze");
    });
  });
}
