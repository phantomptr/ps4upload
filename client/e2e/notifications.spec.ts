// Notifications in a real browser, against the made-up engine (fixtures/engine.ts): what the app
// told you, the helper's messages on the PS4 and how you are told. No engine runs and no PS4 is
// contacted.
import { expect, test, type Page } from "@playwright/test";
import {
  FAILED_500,
  INTERNAL,
  INTERNAL_TEXT,
  bodyOf,
  mockEngine,
  openScreen,
  seedConsole,
  watchErrors,
} from "./fixtures/engine";

async function seedActivity(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const now = Date.now();
    window.localStorage.setItem(
      "ps4upload.activity.v1",
      JSON.stringify([
        { id: "a", kind: "upload", label: "game.pkg", startedAt: now - 20_000, endedAt: now - 10_000, outcome: "done", bytes: 5_000_000 },
        { id: "b", kind: "install", label: "update.pkg", startedAt: now - 9_000, endedAt: now - 5_000, outcome: "failed", error: "No room on the PS4" },
      ]),
    );
  });
}

test("This app says nothing ended yet when nothing has", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/notifications", "Notifications");
  await expect(page.getByRole("tab", { name: "This app" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("Nothing yet. Uploads, installs and sends show up here when they end.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Clear all" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("This app lists what ended, with the failure's reason, and Clear all empties it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedActivity(page);
  await mockEngine(page);
  await openScreen(page, "/notifications", "Notifications");
  const list = page.getByTestId("notif-app-list");
  await expect(list.getByText("game.pkg")).toBeVisible();
  await expect(list.getByText("update.pkg")).toBeVisible();
  await expect(list.getByText("No room on the PS4")).toBeVisible();
  await page.getByRole("button", { name: "Clear all" }).click();
  await expect(page.getByText("Nothing yet. Uploads, installs and sends show up here when they end.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("On the PS4 asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/notifications?tab=ps4");
  await expect(page.getByRole("tab", { name: "On the PS4" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("On the PS4 lists the helper's messages and clears them after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let cleared: Record<string, unknown> | null = null;
  let shown = true;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/notif/list" && !shown) return { body: { ok: true, notifications: [], next_seq: 1 } };
    if (path === "/api/ps4/notif/clear") {
      cleared = bodyOf(req);
      shown = false;
    }
    return undefined;
  });
  await page.goto("/#/notifications?tab=ps4");
  await expect(page.getByText("PS4Upload 0.0.2 ready")).toBeVisible();
  await page.getByRole("button", { name: "Clear list" }).click();
  const ask = page.getByRole("alertdialog", { name: "Clear the list?" });
  await expect(ask.getByText("The 1 notifications the helper showed", { exact: false })).toBeVisible();
  await ask.getByRole("button", { name: "Clear list" }).click();
  await expect(page.getByText("The helper has shown nothing since it started.")).toBeVisible();
  expect(cleared).toMatchObject({ addr: "192.0.2.10" });
  expect(errors).toEqual([]);
});

test("On the PS4 shows a failed list in plain words", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/notif/list" ? INTERNAL : undefined));
  await page.goto("/#/notifications?tab=ps4");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Settings turns off the in-app messages and keeps the choice", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/notifications?tab=settings");
  await expect(page.getByRole("tab", { name: "Settings" })).toHaveAttribute("aria-selected", "true");
  const toasts = page.getByRole("checkbox", { name: /^Show a message when a job finishes or fails/ });
  await expect(toasts).toBeChecked();
  await toasts.uncheck();
  await page.reload();
  await expect(page.getByRole("checkbox", { name: /^Show a message when a job finishes or fails/ })).not.toBeChecked();
  const kept = await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.settings.v1") ?? "{}"));
  expect(kept).toMatchObject({ toasts: false });
  expect(errors).toEqual([]);
});
