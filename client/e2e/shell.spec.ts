// The app's frame in a real browser, against a made-up engine (fixtures/engine.ts): Help's deep
// links, the phone's More screen, Home's cards and Bug Report's draft. No console is contacted.
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("a Help link opens its answer in its topic", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/faq?item=fan");
  await expect(page.getByRole("heading", { level: 1, name: "Help", exact: true })).toBeVisible();
  await expect(page.getByRole("tab", { name: /The PS4/ })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator('[data-faq-item="fan"] details')).toHaveAttribute("open", "");
  // A search looks in every topic.
  await page.getByPlaceholder("Search the questions").fill("SmartScreen");
  await expect(page.locator("[data-faq-item]")).toHaveCount(1);
  // A screen's Help link lands on its answer.
  await openScreen(page, "/activity", "Activity & Logs");
  await page.getByTestId("page-help").click();
  await expect(page.locator('[data-faq-item="logs"] details')).toHaveAttribute("open", "");
  expect(errors).toEqual([]);
});

test("on a phone, More lists every screen and finds one by name", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/home", "Home");
  await page.locator("[data-bottom-nav]").getByRole("link", { name: "More", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "More", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Files & Storage" })).toBeVisible();
  await page.getByPlaceholder("Search screens").fill("proc");
  await page.getByRole("link", { name: "Processes" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Processes", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Bug Report keeps what was written and says what goes in", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/bug-report", "Bug Report");
  await page.getByLabel("What happened?").fill("It froze on Install");
  await expect(page.getByTestId("bug-included")).toContainText("PS4 helper logs");
  await openScreen(page, "/home", "Home");
  await openScreen(page, "/bug-report", "Bug Report");
  await expect(page.getByLabel("What happened?")).toHaveValue("It froze on Install");
  // "When did it happen?": the report asks for the engine's log from then on.
  await page.getByTestId("bug-range").getByRole("button", { name: "Last 6 hours" }).click();
  const sent = page.waitForRequest((r) => r.url().includes("/api/bugreport") && r.method() === "POST");
  await page.getByRole("button", { name: "Create report" }).click();
  const body = (await sent).postDataJSON() as { since_ms?: number };
  expect(Date.now() - (body.since_ms ?? 0)).toBeGreaterThan(5.9 * 3600_000);
  expect(Date.now() - (body.since_ms ?? 0)).toBeLessThan(6.1 * 3600_000);
  expect(errors).toEqual([]);
});

test("the bell's See all opens Notifications, with its three tabs", async ({ page }) => {
  const errors = watchErrors(page);
  await mockEngine(page);
  await seedConsole(page);
  await page.goto("/#/home");
  await page.getByTestId("inbox-bell").locator("visible=true").first().click();
  await page.getByRole("dialog", { name: "Notifications" }).getByRole("link", { name: "See all" }).click();
  await expect(page).toHaveURL(/#\/notifications$/);
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { name: "Notifications", level: 1 })).toBeVisible();
  await main.getByRole("tab", { name: "Settings" }).click();
  await expect(page).toHaveURL(/tab=settings/);
  await main.getByRole("tab", { name: "On the PS4" }).click();
  await expect(page).toHaveURL(/tab=ps4/);
  expect(errors.errors).toEqual([]);
});
