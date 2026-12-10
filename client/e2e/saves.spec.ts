// Saves in a real browser, against the made-up engine (fixtures/engine.ts): the games with saves,
// a backup of one and of all, a game with nothing left to back up, no saves, and a list that could
// not be read. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const SAVES = {
  body: {
    titles: [
      { user: "10c8cf6e", title_id: "CUSA07211", size: 4096, saves: [{ name: "SAVE0", size: 2048, complete: true }, { name: "SAVE1", size: 2048, complete: false }] },
      { user: "10c8cf6e", title_id: "CUSA00002", size: 1024, saves: [{ name: "SAVE0", size: 1024, complete: true }] },
    ],
  },
};
const GAMES = { body: { games: [{ title_id: "CUSA07211", name: "Game One", version: "01.03", kind: "game", size: 1 }] } };

test("Saves asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/saves", "Saves");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("the games with saves are listed by name, with each save", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/saves" ? SAVES : path === "/api/ps4/games" ? GAMES : undefined));
  await openScreen(page, "/saves", "Saves");
  await expect(page.getByText("Games with saves: 2")).toBeVisible();
  await expect(page.getByText("Game One", { exact: true })).toBeVisible();
  // A game the PS4 doesn't name shows its title ID.
  await expect(page.getByText("CUSA00002", { exact: true }).first()).toBeVisible();
  await page.getByText("Show the saves").first().click();
  await expect(page.getByText("SAVE1", { exact: true })).toBeVisible();
  await expect(page.getByText("Incomplete")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Back up copies one game's saves and says where they went", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/ps4/saves/backup") {
      sent = bodyOf(req);
      return { body: { title_id: "CUSA07211", folder: "/backups/CUSA07211/20261209", files: 2, bytes: 4096 } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Saves");
  await page.getByRole("button", { name: "Back up", exact: true }).first().click();
  await expect(page.getByText("Saved to /backups/CUSA07211/20261209")).toBeVisible();
  expect(sent).toEqual({ addr: "192.0.2.10", title_id: "CUSA07211" });
  expect(errors).toEqual([]);
});

test("Back up all backs up every game and counts them", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const backedUp: string[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/saves/backup") {
      const id = String(bodyOf(req).title_id);
      backedUp.push(id);
      return { body: { title_id: id, folder: `/backups/${id}`, files: 1, bytes: 1 } };
    }
    return undefined;
  });
  await openScreen(page, "/saves", "Saves");
  await page.getByRole("button", { name: "Back up all" }).click();
  await expect(page.getByText("Backed up 2 of 2 games.")).toBeVisible();
  expect(backedUp.sort()).toEqual(["CUSA00002", "CUSA07211"]);
  expect(errors).toEqual([]);
});

test("a game with no saves left to back up is said so", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 404/);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves") return SAVES;
    if (path === "/api/ps4/saves/backup") return { status: 404, body: { error: "no saves", reason: "not_found" } };
    return undefined;
  });
  await openScreen(page, "/saves", "Saves");
  await page.getByRole("button", { name: "Back up", exact: true }).first().click();
  await expect(page.getByText("This game has no saves to back up now.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("no saves on the PS4: the list says so and Back up all stays off", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/saves" ? { body: { titles: [] } } : undefined));
  await openScreen(page, "/saves", "Saves");
  await expect(page.getByText("No saves on this PS4.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Back up all" })).toBeDisabled();
  expect(errors).toEqual([]);
});

test("a list that could not be read is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/saves" ? (fail ? INTERNAL : SAVES) : undefined));
  await openScreen(page, "/saves", "Saves");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT }).first()).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).first().click();
  await expect(page.getByText("Games with saves: 2")).toBeVisible();
  expect(errors).toEqual([]);
});
