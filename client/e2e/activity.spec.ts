// Activity & Logs › Tasks › History in a real browser, against the made-up engine
// (fixtures/engine.ts): the jobs that ended, filtered and cleared, and the addresses that open each
// tab. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const TITLE = "Activity & Logs";

async function seedHistory(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const now = Date.now();
    window.localStorage.setItem(
      "ps4upload.activity.v1",
      JSON.stringify([
        { id: "a", kind: "upload", label: "game.pkg", addr: "192.0.2.10", detail: "/data/pkg", startedAt: now - 60_000, endedAt: now - 30_000, outcome: "done", bytes: 5_000_000 },
        { id: "b", kind: "install", label: "update.pkg", startedAt: now - 20_000, endedAt: now - 10_000, outcome: "failed", error: "No room on the PS4" },
        { id: "c", kind: "payload", label: "ftp.elf", startedAt: now - 9_000, endedAt: now - 8_000, outcome: "stopped" },
      ]),
    );
  });
}

const history = (page: Page) => page.getByRole("main");

test("History says nothing ran yet when nothing has", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/activity", TITLE);
  await expect(page.getByRole("tab", { name: "History" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("Nothing yet. Uploads, installs and the other jobs you start show up here.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Clear", exact: true })).toBeDisabled();
  expect(errors).toEqual([]);
});

test("History lists each job with how it ended, its PS4 and its folder", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await seedHistory(page);
  await mockEngine(page);
  await openScreen(page, "/activity", TITLE);
  const main = history(page);
  await expect(main.getByText("game.pkg", { exact: true })).toBeVisible();
  await expect(main.getByText("Living room", { exact: true }).first()).toBeVisible();
  await expect(main.getByText("/data/pkg", { exact: true })).toBeVisible();
  await expect(main.getByText("took 0:30", { exact: true })).toBeVisible();
  await expect(main.getByText("No room on the PS4")).toBeVisible();
  await expect(main.getByText("ftp.elf", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the filters narrow History by kind and by result", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedHistory(page);
  await mockEngine(page);
  await openScreen(page, "/activity", TITLE);
  const main = history(page);
  await main.getByRole("combobox", { name: "Kind" }).selectOption("install");
  await expect(main.getByText("update.pkg", { exact: true })).toBeVisible();
  await expect(main.getByText("game.pkg", { exact: true })).toHaveCount(0);
  await main.getByRole("combobox", { name: "Result" }).selectOption("done");
  await expect(page.getByText("Nothing matches these filters.")).toBeVisible();
  await main.getByRole("combobox", { name: "Kind" }).selectOption("all");
  await expect(main.getByText("game.pkg", { exact: true })).toBeVisible();
  await expect(main.getByText("update.pkg", { exact: true })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Clear removes the shown entries after asking, and only those", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedHistory(page);
  await mockEngine(page);
  await openScreen(page, "/activity", TITLE);
  const main = history(page);
  await main.getByRole("combobox", { name: "Result" }).selectOption("failed");
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Clear the history" });
  await expect(dialog.getByText("Remove the 1 entries shown from the history?", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(page.getByText("Nothing matches these filters.")).toBeVisible();
  await main.getByRole("combobox", { name: "Result" }).selectOption("all");
  await expect(main.getByText("game.pkg", { exact: true })).toBeVisible();
  await expect(main.getByText("update.pkg", { exact: true })).toHaveCount(0);
  // Kept on this device.
  const kept = await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.activity.v1") ?? "[]") as { id: string }[]);
  expect(kept.map((e) => e.id).sort()).toEqual(["a", "c"]);
  expect(errors).toEqual([]);
});

test("each address opens its own tab: /transfers is Now, /logs is Logs", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/transfers", TITLE);
  await expect(page.getByRole("tab", { name: "Now" })).toHaveAttribute("aria-selected", "true");
  await openScreen(page, "/logs", TITLE);
  await expect(page.getByRole("tab", { name: "Logs", exact: true })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("tab", { name: "Tasks" }).click();
  await expect(page).toHaveURL(/tab=tasks/);
  await page.getByRole("tab", { name: "Stats" }).click();
  await expect(page).toHaveURL(/view=stats/);
  await expect(page.getByRole("tab", { name: "Stats" })).toHaveAttribute("aria-selected", "true");
  expect(errors).toEqual([]);
});

test("the header's Bug Report and History's Open Transfers lead to their screens", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/activity", TITLE);
  await page.getByRole("link", { name: "Open Transfers" }).click();
  await expect(page.getByRole("tab", { name: "Now" })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("main").getByRole("link", { name: "Bug Report" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Bug Report", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});
