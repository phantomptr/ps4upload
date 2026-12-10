// Help (FAQ, What's new, About) in a real browser, against the made-up engine
// (fixtures/engine.ts): the FAQ's topics and search, the release notes, and the versions on About.
// No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, TEST_PS4, VERSION, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("the FAQ opens on Getting started, and a topic tab shows its questions", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/faq", "Help");
  const topics = page.getByRole("tablist", { name: "FAQ topics" });
  await expect(topics.getByRole("tab", { name: /Getting started/ })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("What is PS4Upload?")).toBeVisible();
  await topics.getByRole("tab", { name: /Games/ }).click();
  await expect(page).toHaveURL(/topic=games/);
  await expect(page.getByText("How do I install a game, an update or an add-on?")).toBeVisible();
  await expect(page.getByText("What is PS4Upload?")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a question opens its answer when pressed", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/faq", "Help");
  const item = page.locator('[data-faq-item="what"] details');
  await expect(item).not.toHaveAttribute("open", "");
  await page.getByText("What is PS4Upload?").click();
  await expect(item).toHaveAttribute("open", "");
  await expect(item.getByRole("button", { name: "Copy link" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Copy link puts the answer's own address on the clipboard", async ({ page, context }) => {
  const { errors } = watchErrors(page);
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await mockEngine(page);
  await page.goto("/#/faq?item=what");
  const item = page.locator('[data-faq-item="what"] details');
  await expect(item).toHaveAttribute("open", "");
  await item.getByRole("button", { name: "Copy link" }).click();
  await expect(item.getByText("Link copied")).toBeVisible();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toMatch(/#\/faq\?item=what$/);
  expect(errors).toEqual([]);
});

test("a search with no match says so, and a search from the address opens its matches", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/faq?q=AppImage");
  await expect(page.getByPlaceholder("Search the questions")).toHaveValue("AppImage");
  await expect(page.locator('[data-faq-item="linux"] details')).toHaveAttribute("open", "");
  // While searching, the topic tabs step aside.
  await expect(page.getByRole("tablist", { name: "FAQ topics" })).toHaveCount(0);
  await page.getByPlaceholder("Search the questions").fill("zzzz no such words");
  await expect(page.getByText("No question matches your search.")).toBeVisible();
  await page.getByPlaceholder("Search the questions").fill("");
  await expect(page.getByRole("tablist", { name: "FAQ topics" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("What's new lists the releases under Help's tabs", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/faq", "Help");
  await page.getByRole("tab", { name: "What's new", exact: true }).click();
  await expect(page.getByRole("tab", { name: "What's new", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("main").locator("h3").first()).toBeVisible();
  // The old addresses still land here.
  for (const old of ["/#/whats-new", "/#/changelog"]) {
    await page.goto(old);
    await expect(page).toHaveURL(/#\/faq\?tab=whats-new$/);
  }
  expect(errors).toEqual([]);
});

test("About shows the app's, the engine's and the helper's versions for the PS4 in use", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/about", "Help");
  const versions = page.locator("dl").first();
  await expect(versions.locator("dt", { hasText: "App version" })).toBeVisible();
  await expect(versions.locator("dd").filter({ hasText: VERSION }).first()).toBeVisible();
  await expect(versions.getByText(TEST_PS4.name)).toBeVisible();
  await expect(versions.getByText(TEST_PS4.addr)).toBeVisible();
  await expect(versions.locator("dt", { hasText: "Firmware" })).toBeVisible();
  await expect(versions.getByText("9.00", { exact: true })).toBeVisible();
  await expect(page.getByText("Tested on a PS4 Pro with firmware 9.00.", { exact: false })).toBeVisible();
  expect(errors).toEqual([]);
});

test("About with no PS4 and no engine says so", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await mockEngine(page, (path) => (path === "/api/version" ? INTERNAL : undefined));
  await openScreen(page, "/about", "Help");
  const versions = page.locator("dl").first();
  await expect(versions.getByText("Not answering")).toBeVisible();
  await expect(versions.getByText("No PS4 added yet.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("About links to What's new and to Thanks", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/about", "Help");
  await page.getByRole("link", { name: "What's new and updates" }).click();
  await expect(page.getByRole("tab", { name: "What's new", exact: true })).toHaveAttribute("aria-selected", "true");
  await page.goBack();
  await page.getByRole("link", { name: "Thanks, and more ways to support" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Thank you", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});
