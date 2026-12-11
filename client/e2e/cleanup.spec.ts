// Cleanup in a real browser, against the made-up engine (fixtures/engine.ts): leftovers in the
// data folder are found, picked and deleted after asking. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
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

test("Cleanup asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/cleanup", "Clean Up");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: "Open Connection" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Connection", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Cleanup says what to press before a look, then lists the leftovers by kind", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/cleanup", "Clean Up");
  await expect(page.getByText("Press Look for leftovers to find files the PS4 no longer needs.")).toBeVisible();
  await expect(page.getByRole("button", { name: /^Delete 0/ })).toBeDisabled();
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await expect(page.getByRole("region", { name: "Package files" })).toContainText("game.pkg");
  await expect(page.getByRole("region", { name: "Empty folders" })).toContainText("/data/empty");
  await expect(page.getByRole("button", { name: "Look again" })).toBeVisible();
  expect(asked).toContain("/api/ps4/cleanup/scan");
  expect(errors).toEqual([]);
});

test("Cleanup deletes the picked leftovers after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/cleanup/delete") {
      sent = bodyOf(req);
      return { body: { jobs: [{ path: "/data/pkg/game.pkg", job: "d1" }], refused: [] } };
    }
    return undefined;
  });
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  const packages = page.getByRole("region", { name: "Package files" });
  await packages.getByRole("button", { name: "Select all" }).click();
  await expect(packages.getByRole("button", { name: "Select none" })).toBeVisible();
  await page.getByRole("button", { name: /^Delete 1 \(/ }).click();
  const dialog = page.getByRole("dialog", { name: "Delete 1 items?" });
  await expect(dialog.getByText("This can't be undone.", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText(/^Deleted 1: .* freed$/)).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10", paths: ["/data/pkg/game.pkg"] });
  // The deleted file leaves the list; the empty folder stays.
  await expect(page.getByRole("region", { name: "Package files" })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Empty folders" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Cancel in the delete question deletes nothing", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await page.getByRole("region", { name: "Empty folders" }).getByRole("checkbox").check();
  await page.getByRole("button", { name: /^Delete 1 \(/ }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(asked).not.toContain("/api/ps4/cleanup/delete");
  expect(errors).toEqual([]);
});

test("Cleanup says so when there is nothing to clean up", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/cleanup/scan"
      ? {
          body: {
            id: "e1",
            kind: "cleanup",
            path: "/data",
            state: "done",
            dirs_scanned: 1,
            files: 0,
            bytes: 0,
            skipped: 0,
            elapsed_ms: 5,
            items: [],
            total_bytes: 0,
          },
        }
      : undefined,
  );
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await expect(page.getByText("Nothing to clean up: no leftovers in the data folder.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a failed look is shown in plain words and can be retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/cleanup/scan" && fail ? INTERNAL : undefined));
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByRole("region", { name: "Package files" })).toBeVisible();
  expect(errors).toEqual([]);
});
