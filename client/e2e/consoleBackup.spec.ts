// "Back up before a reset": what the backup lacks is said where somebody about to reset reads it.
import { expect, test } from "@playwright/test";
import { mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

const status = (over: Record<string, unknown>) => ({
  body: { id: "b1", state: "done", step: "done", files: 12, bytes: 1048576, folder: "/tmp/console-backups/x", skipped: [], saves_missing: [], ...over },
});

test("the games whose saves are missing are named, by title or by ID", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/games") return { body: { games: [{ title_id: "CUSA00001", name: "Harbor Lights", version: "01.00", size: 1 }] } };
    if (path === "/api/ps4/backup/b1")
      return status({ skipped: ["saves of CUSA00001", "saves of CUSA00002", "/user/settings"], saves_missing: ["CUSA00001", "CUSA00002"] });
    return undefined;
  });
  await page.goto("/#/console-backup");
  await page.getByRole("button", { name: "Back up this PS4" }).click();
  const missing = page.getByTestId("cbackup-saves-missing");
  await expect(missing.getByRole("listitem")).toHaveText(["Harbor Lights (CUSA00001)", "CUSA00002"]);
  await expect(missing).toContainText("make the backup again before you reset it");
  // The rest is still counted, without the games.
  await expect(page.getByText(/^1 items could not be read/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("a complete backup says nothing is missing", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/#/console-backup");
  await page.getByRole("button", { name: "Back up this PS4" }).click();
  await expect(page.getByText(/Backed up: 12 files/)).toBeVisible();
  await expect(page.getByTestId("cbackup-saves-missing")).toHaveCount(0);
  await expect(page.getByText(/could not be read/)).toHaveCount(0);
});
