// Saved archive passwords, and a running list of links among the running jobs, against a made-up
// engine.
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("archive passwords are added and removed in Settings, and never come back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let passwords: { id: string; added_at_ms: number; opened: string | null }[] = [];
  const sent: string[] = [];
  await mockEngine(page, (path, req) => {
    if (!path.startsWith("/api/archive-passwords")) return undefined;
    sent.push(`${req.method()} ${path} ${req.postData() ?? ""}`.trim());
    if (req.method() === "POST") passwords = [{ id: "p1", added_at_ms: 1_800_000_000_000, opened: "Game One.part1.rar" }];
    if (req.method() === "DELETE") passwords = [];
    return { body: { count: passwords.length, max: 50, passwords } };
  });
  await openScreen(page, "/settings#archive_passwords", "Settings");
  const card = page.getByTestId("archive-passwords");
  await expect(card.getByText("Saved: 0 of 50")).toBeVisible();
  await card.locator('input[type="password"]').fill("secret-word");
  await card.getByRole("button", { name: "Add" }).click();
  await expect(card.getByText("Saved: 1 of 50")).toBeVisible();
  await expect(card.locator('input[type="password"]')).toHaveValue("");
  await expect(card.getByText("Last opened Game One.part1.rar", { exact: false })).toBeVisible();
  if (process.env.SHOTS) await card.screenshot({ path: `${process.env.SHOTS}/passwords.png` });
  await card.getByRole("button", { name: /^Remove/ }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove" }).click();
  await expect(card.getByText("Saved: 0 of 50")).toBeVisible();
  expect(sent.filter((s) => !s.startsWith("GET"))).toEqual([
    'POST /api/archive-passwords {"password":"secret-word"}',
    "DELETE /api/archive-passwords/p1",
  ]);
  expect(errors).toEqual([]);
});

test("a running list of links is a running job, and leads to its card", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let state = "running";
  await mockEngine(page, (path) => {
    if (path !== "/api/archive-links") return undefined;
    const link = { id: "a", name: "Game One.part2.rar", status: state === "running" ? "running" : "done", written: 2e9, total: 5e9 };
    return { body: { lists: [{ id: "l1", console: "192.0.2.10", install: true, state, active: state === "running", links: [link], units: [] }] } };
  });
  await openScreen(page, "/tasks", "Activity");
  const bar = page.getByTestId("status-running");
  await expect(bar).toContainText("Game One.part2.rar");
  await expect(page.getByTestId("running-link-lists").getByText("(40%)", { exact: false })).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: "Open the list" }).click();
  const card = page.getByTestId("link-lists");
  await expect(card).toBeInViewport();
  await expect(card.getByText("Game One.part2.rar")).toBeVisible();
  // From the bar too.
  await page.evaluate(() => window.scrollTo(0, 0));
  await openScreen(page, "/tasks", "Activity");
  await bar.click();
  await expect(card).toBeInViewport();
  state = "done";
  await expect(bar).toContainText("Nothing running", { timeout: 15_000 });
  expect(errors).toEqual([]);
});
