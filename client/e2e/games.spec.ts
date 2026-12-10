// Games › On PS4 in a real browser, against the made-up engine (fixtures/engine.ts): the installed
// games and apps, the search and filters, a game's details and Uninstall after asking, and the
// tabs. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const GAMES = {
  body: {
    games: [
      {
        title_id: "CUSA07211",
        name: "Game One",
        content_id: "UP0000-CUSA07211_00-GAMEONE000000000",
        version: "01.03",
        kind: "game",
        size: 30e9,
        location: "internal",
        add_ons: [{ content_id: "UP0000-CUSA07211_00-DLC0000000000001", title: "Extra Pack" }],
      },
      { title_id: "CUSA00002", name: "Game Two", version: "01.00", kind: "game", size: 10e9, location: "extended" },
      { title_id: "CUSA99999", name: "Media Player", version: "02.00", kind: "app", size: 1e9, location: "internal" },
    ],
  },
};

const list = (page: Page) => page.getByRole("region", { name: "Installed" });

test("Games asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/games", "Games");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("the installed games and apps are listed and counted", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/games" ? GAMES : undefined));
  await openScreen(page, "/games", "Games");
  await expect(page.getByRole("tab", { name: "On PS4" })).toHaveAttribute("aria-selected", "true");
  await expect(list(page).getByRole("button", { name: /Game One/ })).toBeVisible();
  await expect(list(page).getByRole("button", { name: /Media Player/ })).toBeVisible();
  const stats = page.getByTestId("games-stats");
  await expect(stats).toContainText("Games2");
  await expect(stats).toContainText("Apps1");
  await expect(page.getByText("3 of 3", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the search finds a game by title ID, and the Apps filter keeps the apps", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/games" ? GAMES : undefined));
  await openScreen(page, "/games", "Games");
  const search = page.getByPlaceholder("Search by name or title ID");
  await search.fill("CUSA00002");
  await expect(list(page).getByRole("button", { name: /Game Two/ })).toBeVisible();
  await expect(list(page).getByRole("button", { name: /Game One/ })).toHaveCount(0);
  await expect(page.getByText("1 of 3", { exact: true })).toBeVisible();
  await search.fill("no such game");
  await expect(page.getByText("Nothing matches your search.")).toBeVisible();
  await search.fill("");
  await page.getByRole("group", { name: "Show" }).getByRole("button", { name: /^Apps/ }).click();
  await expect(list(page).getByRole("button", { name: /Media Player/ })).toBeVisible();
  await expect(list(page).getByRole("button", { name: /Game One/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a game's details show its IDs, version, storage and add-ons", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/games" ? GAMES : undefined));
  await openScreen(page, "/games", "Games");
  await list(page).getByRole("button", { name: /Game One/ }).click();
  const dialog = page.getByRole("dialog", { name: "Game One" });
  await expect(dialog.getByText("CUSA07211", { exact: true })).toBeVisible();
  await expect(dialog.getByText("UP0000-CUSA07211_00-GAMEONE000000000")).toBeVisible();
  await expect(dialog.getByText("01.03", { exact: true })).toBeVisible();
  await expect(dialog.getByText("Internal storage")).toBeVisible();
  await expect(dialog.getByText("Extra Pack")).toBeVisible();
  await dialog.getByRole("button", { name: "Close", exact: true }).last().click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Uninstall asks first, then asks the engine and reads the list again", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let removed: Record<string, unknown> | null = null;
  let refreshed = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/uninstall") {
      removed = bodyOf(req);
      return { body: { ok: true } };
    }
    if (path === "/api/ps4/games") {
      if (new URL(req.url()).searchParams.get("refresh") === "1") refreshed = true;
      return GAMES;
    }
    return undefined;
  });
  await openScreen(page, "/games", "Games");
  await list(page).getByRole("button", { name: /Game Two/ }).click();
  const dialog = page.getByRole("dialog", { name: "Game Two" });
  await expect(dialog.getByText("Extended storage")).toBeVisible();
  await dialog.getByRole("button", { name: "Uninstall" }).click();
  await expect(dialog.getByText("Uninstall Game Two? This removes the game, its update and add-ons from the PS4. Save data stays.")).toBeVisible();
  await dialog.getByRole("button", { name: "Uninstall" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(removed).toMatchObject({ addr: "192.0.2.10", title_id: "CUSA00002", what: "game" });
  await expect.poll(() => refreshed).toBe(true);
  expect(errors).toEqual([]);
});

test("no games on the PS4: the list says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/games", "Games");
  await expect(page.getByText("No games or apps found on this PS4.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a list that could not be read is shown in plain words, and Refresh reads it again", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/games" ? (fail ? INTERNAL : GAMES) : undefined));
  await openScreen(page, "/games", "Games");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await list(page).getByRole("button", { name: "Refresh" }).click();
  await expect(list(page).getByRole("button", { name: /Game One/ })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the tabs keep their place in the address", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/games", "Games");
  await page.getByRole("tab", { name: "Collection" }).click();
  await expect(page).toHaveURL(/tab=collection/);
  await page.getByRole("tab", { name: "Library" }).click();
  await expect(page).toHaveURL(/tab=library/);
  await page.getByRole("tab", { name: "On PS4" }).click();
  await expect(page).not.toHaveURL(/tab=/);
  // The old addresses open their tab.
  await page.goto("/#/library");
  await expect(page.getByRole("tab", { name: "Library" })).toHaveAttribute("aria-selected", "true");
  expect(errors).toEqual([]);
});
