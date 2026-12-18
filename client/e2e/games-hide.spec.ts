// Hiding a title from the Games grid, against the made-up engine (fixtures/engine.ts): an app the
// PS4 has shows on the grid like a game; its ⋯ menu hides it, the Hidden chip (there once
// something is hidden) shows only it, and its menu brings it back. No PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

const GAMES: Answer = {
  body: {
    games: [
      { title_id: "CUSA00002", name: "Game Two", version: "01.00", kind: "game", size: 10e9, location: "internal" },
      { title_id: "CUSA99999", name: "Media Player", version: "02.00", kind: "app", size: 1e9, location: "internal" },
    ],
  },
};
const answers = (path: string): Answer | undefined => (path === "/api/ps4/games" ? GAMES : undefined);

const cards = (page: Page) => page.getByTestId("game-card");
const card = (page: Page, name: string) => cards(page).filter({ has: page.getByRole("button", { name, exact: true }) });

test("hide an app from the Games grid and show it again", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, answers);
  await openScreen(page, "/games", "Games");
  const app = card(page, "Media Player");
  const game = card(page, "Game Two");
  const chip = page.getByTestId("games-hidden-chip");
  await expect(app).toBeVisible();
  await expect(chip).toHaveCount(0);

  await page.getByRole("button", { name: "More actions: Media Player" }).click();
  await page.getByRole("menuitem", { name: "Hide from Games" }).click();
  await expect(app).toHaveCount(0);
  await expect(game).toBeVisible();
  await expect(chip).toHaveText(/Hidden\s*1/);
  // The counts leave it out too.
  await expect(page.getByTestId("games-stats")).toContainText("Apps0");
  expect(await page.evaluate(() => localStorage.getItem("ps4upload.games.hidden.v1"))).toBe('["CUSA99999"]');

  // On: only the hidden titles, and All is no longer the pressed chip.
  const all = page.getByRole("group", { name: "Filters" }).getByRole("button", { name: /^All/ });
  await chip.click();
  await expect(chip).toHaveAttribute("aria-pressed", "true");
  await expect(all).toHaveAttribute("aria-pressed", "false");
  await expect(app).toBeVisible();
  await expect(game).toHaveCount(0);

  // All switches the Hidden filter off, like any other chip.
  await all.click();
  await expect(chip).toHaveAttribute("aria-pressed", "false");
  await expect(app).toHaveCount(0);
  await expect(game).toBeVisible();

  // The last hidden title shown again: the chip goes, and the grid is back on All.
  await chip.click();
  await page.getByRole("button", { name: "More actions: Media Player" }).click();
  await page.getByRole("menuitem", { name: "Show in Games" }).click();
  await expect(chip).toHaveCount(0);
  await expect(app).toBeVisible();
  await expect(game).toBeVisible();

  // The chip went off with it: hiding again takes the app off the grid.
  await page.getByRole("button", { name: "More actions: Media Player" }).click();
  await page.getByRole("menuitem", { name: "Hide from Games" }).click();
  await expect(app).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Select mode hides several at once and unhides them from the Hidden chip", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, answers);
  await openScreen(page, "/games", "Games");
  await expect(cards(page)).toHaveCount(2);
  await page.getByRole("button", { name: "Select", exact: true }).click();
  const bar = page.getByTestId("games-selection");
  await bar.getByRole("button", { name: "Select all 2" }).click();
  await bar.getByRole("button", { name: "Hide", exact: true }).click();
  await expect(bar).toHaveCount(0);
  await expect(cards(page)).toHaveCount(0);
  const chip = page.getByTestId("games-hidden-chip");
  await expect(chip).toHaveText(/Hidden\s*2/);

  await chip.click();
  await expect(cards(page)).toHaveCount(2);
  await page.getByRole("button", { name: "Select", exact: true }).click();
  await bar.getByRole("button", { name: "Select all 2" }).click();
  await bar.getByRole("button", { name: "Unhide", exact: true }).click();
  await expect(chip).toHaveCount(0);
  await expect(cards(page)).toHaveCount(2);
  expect(errors).toEqual([]);
});
