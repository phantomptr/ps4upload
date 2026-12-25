// Games in a real browser, against the made-up engine (fixtures/engine.ts): one grid of what the
// PS4 has and what is on this computer, its search, filters, table and selection, the folders, and
// the old addresses. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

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

const copy = (path: string, extra: Record<string, unknown> = {}) => ({
  path,
  file: path.split("/").pop(),
  size: 100,
  content_id: "UP0000-CUSA07211_00-GAMEONE000000000",
  title_id: "CUSA07211",
  title: "Game One",
  kind: "game",
  version: "01.00",
  on_ps4: "installed",
  origin: "folder",
  place: path.slice(0, path.lastIndexOf("/")),
  newest: true,
  ...extra,
});

/** On this computer: Game One with a newer update (and a copy twice), and one the PS4 lacks. */
const LIBRARY = {
  folders: ["/games"],
  ps4: true,
  missing_folders: ["/games/gone"],
  titles: [
    {
      title_id: "CUSA07211",
      name: "Game One",
      kind: "game",
      state: "update_available",
      installed: { version: "01.03", location: "internal", size: 30e9, add_ons: 1 },
      newest_version: "01.05",
      copies: [copy("/games/one.pkg"), copy("/backup/one.pkg", { extra: "same", kept: "/games/one.pkg" }), copy("/games/one-u5.pkg", { kind: "update", version: "01.05", on_ps4: "newer" })],
      size: 300,
      reclaimable: 100,
      install_next: ["/games/one-u5.pkg"],
      install_next_size: 100,
    },
    {
      title_id: "CUSA00009",
      name: "Game Nine",
      kind: "game",
      state: "not_installed",
      newest_version: "01.00",
      copies: [copy("/games/nine.pkg", { title_id: "CUSA00009", title: "Game Nine", on_ps4: "not_installed" })],
      size: 100,
      install_next: ["/games/nine.pkg"],
      install_next_size: 100,
    },
  ],
  totals: {},
};

/** The PS4's games, and (with `here`) this computer's. */
const answers = (here = false) => (path: string): Answer | undefined => {
  if (path === "/api/ps4/games") return GAMES;
  if (here && path === "/api/collection/settings") return { body: { folders: ["/games"], online_covers: false, trash: true } };
  if (here && path === "/api/collection/library") return { body: LIBRARY };
  return undefined;
};

const grid = (page: Page) => page.getByTestId("games-grid");
const cards = (page: Page) => page.getByTestId("game-card");
const card = (page: Page, name: string) => cards(page).filter({ has: page.getByRole("button", { name, exact: true }) });

test("with no PS4 and no folder, Games asks for a folder and says a PS4 is missing", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/games", "Games");
  await expect(page.getByText("Add a PS4 to see what it has of each game", { exact: false })).toBeVisible();
  await expect(page.getByText("Add the folder that holds your games")).toBeVisible();
  expect(errors).toEqual([]);
});

test("what the PS4 has is one grid: games and apps, counted", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, answers());
  await openScreen(page, "/games", "Games");
  await expect(cards(page)).toHaveCount(3);
  await expect(page.getByRole("tab")).toHaveCount(0);
  const stats = page.getByTestId("games-stats");
  await expect(stats).toContainText("Games2");
  await expect(stats).toContainText("Apps1");
  await page.getByRole("radio", { name: "Apps" }).click();
  await expect(cards(page)).toHaveCount(1);
  await expect(card(page, "Media Player")).toBeVisible();
  expect(errors).toEqual([]);
});

test("games here and on the PS4 are each there once, and the filters narrow them", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, answers(true));
  await openScreen(page, "/games", "Games");
  await expect(cards(page)).toHaveCount(4);
  await expect(card(page, "Game One").getByText("Update 01.05")).toBeVisible();
  await expect(card(page, "Game One").getByText("Duplicate")).toBeVisible();
  await expect(card(page, "Game Two").getByText("On the PS4 only")).toBeVisible();
  await expect(page.getByText("The last scan skipped what it could not find: /games/gone", { exact: false })).toBeVisible();

  const onPs4 = page.getByRole("group", { name: "On this PS4" });
  await onPs4.getByRole("button", { name: /^Not installed/ }).click();
  await expect(cards(page)).toHaveCount(1);
  await expect(card(page, "Game Nine")).toBeVisible();
  await onPs4.getByRole("button", { name: /^Updates/ }).click();
  await expect(card(page, "Game One")).toBeVisible();
  await expect(cards(page)).toHaveCount(1);
  await onPs4.getByRole("button", { name: /^Everything/ }).click();

  const search = page.getByRole("searchbox", { name: "Search the collection" });
  await search.fill("CUSA00002");
  await expect(cards(page)).toHaveCount(1);
  await expect(card(page, "Game Two")).toBeVisible();
  await search.fill("no such game");
  await expect(page.getByText("No games match")).toBeVisible();
  await page.getByRole("button", { name: "Clear search and filters" }).click();
  await expect(cards(page)).toHaveCount(4);
  expect(errors).toEqual([]);
});

test("Bring this PS4 up to date asks, then lists the update", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const listed: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/queue" && req.method() === "POST") {
      listed.push(bodyOf(req));
      return { body: { id: "q1", addr: "192.0.2.10", kind: "install", status: "queued", request: {} } };
    }
    return answers(true)(path);
  });
  await openScreen(page, "/games", "Games");
  await page.getByRole("button", { name: "Bring this PS4 up to date" }).click();
  const ask = page.getByTestId("confirm-dialog");
  await expect(ask).toBeVisible();
  expect(listed).toEqual([]);
  await ask.getByRole("button", { name: "Queue them" }).click();
  await expect.poll(() => JSON.stringify(listed)).toContain("/games/one-u5.pkg");
  expect(listed).toHaveLength(1);
  expect(errors).toEqual([]);
});

test("with updates to add, bringing the PS4 up to date is the one main button beside the games' Play", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => (path === "/api/settings/experimental" ? { body: { launch_games: true } } : answers(true)(path)));
  await openScreen(page, "/games", "Games");
  // Play is on what the PS4 has, and only there.
  await expect(card(page, "Game One").getByTestId("card-play")).toHaveAccessibleName("Play: Game One");
  await expect(card(page, "Game Two").getByTestId("card-play")).toBeVisible();
  // What the update is stays readable beside it.
  const tag = card(page, "Game One").getByText("Update 01.05");
  expect(await tag.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await expect(card(page, "Game Nine").getByTestId("card-play")).toHaveCount(0);
  await expect(page.getByText("Games with an update this PS4 can take from your collection: 1.", { exact: false })).toBeVisible();
  const primary = await page
    .getByRole("main")
    .locator("a, button:not([data-testid=card-play])")
    .evaluateAll((els) => els.filter((e) => e.className.includes("var(--accent-fill)")).map((e) => e.textContent?.trim()));
  expect(primary).toEqual(["Bring this PS4 up to date"]);
  expect(asked).not.toContain("/api/ps4/apps/launch");
  expect(errors).toEqual([]);
});

test("several games are picked and sent to the PS4", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const listed: string[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/queue" && req.method() === "POST") {
      listed.push(JSON.stringify(bodyOf(req)));
      return { body: { id: "q1", addr: "192.0.2.10", kind: "install", status: "queued", request: {} } };
    }
    return answers(true)(path);
  });
  await openScreen(page, "/games", "Games");
  await expect(cards(page)).toHaveCount(4);
  await page.getByRole("button", { name: "Select", exact: true }).click();
  const bar = page.getByTestId("games-selection");
  await expect(bar).toContainText("0 selected");
  await bar.getByRole("button", { name: "Select all 4" }).click();
  await expect(bar).toContainText("4 selected");
  // Each button counts what it can work on.
  await expect(bar.getByRole("button", { name: "Send to PS4… (2)" })).toBeEnabled();
  await bar.getByRole("button", { name: "Send to PS4…" }).click();
  // Only the two with packages here can be sent.
  const dialog = page.getByRole("dialog", { name: "Send 2 games" });
  await expect(dialog.getByRole("checkbox")).toBeChecked();
  await dialog.getByRole("button", { name: /^Send to 1/ }).click();
  await expect.poll(() => listed.length).toBe(2);
  expect(listed.join()).toContain("/games/nine.pkg");
  await expect(bar).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the copies are checked from a game's menu", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let asked: unknown = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/check" && req.method() === "POST") {
      asked = bodyOf(req).paths;
      return { body: { checks: [{ path: "/games/nine.pkg", state: "ok", method: "package" }] } };
    }
    return answers(true)(path);
  });
  await openScreen(page, "/games", "Games");
  await page.getByRole("button", { name: "More actions: Game Nine" }).click();
  await page.getByRole("menuitem", { name: "Check the copy" }).click();
  await expect.poll(() => asked).toEqual(["/games/nine.pkg"]);
  expect(errors).toEqual([]);
});

test("the Library's folders are watched too, and Folders removes one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => {
    if (!localStorage.getItem("ps4upload.library.folders")) localStorage.setItem("ps4upload.library.folders", '["/games","/old library"]');
  });
  let folders = ["/games"];
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/settings") {
      if (req.method() === "PUT") folders = bodyOf(req).folders as string[];
      return { body: { folders, online_covers: false, trash: true } };
    }
    return answers()(path);
  });
  await openScreen(page, "/games", "Games");
  await expect.poll(() => folders).toEqual(["/games", "/old library"]);
  await page.getByRole("button", { name: "Folders", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Collection folders" });
  await dialog.getByRole("button", { name: "Remove /games" }).click();
  await expect.poll(() => folders).toEqual(["/old library"]);
  await expect(dialog.getByText("/games", { exact: true })).toHaveCount(0);
  expect(await page.evaluate(() => localStorage.getItem("ps4upload.library.folders"))).toBe('["/old library"]');
  expect(errors).toEqual([]);
});

test("no games on the PS4: the empty grid asks for a folder", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/games", "Games");
  await expect(page.getByText("Add the folder that holds your games")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a list that could not be read is shown in plain words, and Retry reads it again", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/games" ? (fail ? INTERNAL : GAMES) : undefined));
  await openScreen(page, "/games", "Games");
  const alert = page.getByRole("alert").filter({ hasText: INTERNAL_TEXT });
  await expect(alert).toBeVisible();
  fail = false;
  await alert.getByRole("button", { name: "Retry" }).click();
  await expect(card(page, "Game One")).toBeVisible();
  expect(errors).toEqual([]);
});

test("the old addresses and tabs open the grid", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, answers(true));
  for (const old of ["/collection", "/library", "/games?tab=collection", "/games?tab=library"]) {
    await page.goto(`/#${old}`);
    await expect(grid(page)).toBeVisible();
    await expect(page).toHaveURL(/#\/games$/);
    await expect(cards(page)).toHaveCount(4);
  }
  // What the PS4 has was a tab of its own: the same games, filtered.
  await page.goto("/#/games?tab=ps4");
  await expect(page).toHaveURL(/#\/games$/);
  await expect(cards(page)).toHaveCount(3);
  await expect(card(page, "Game Nine")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the grid can be a table, and the choice is kept", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, answers(true));
  await openScreen(page, "/games", "Games");
  await page.getByRole("radio", { name: "Table" }).click();
  const table = page.getByTestId("collection-table");
  await expect(table.getByRole("cell", { name: "CUSA07211" })).toBeVisible();
  await page.reload();
  await expect(page.getByTestId("collection-table")).toBeVisible();
  await table.getByRole("button", { name: "Game One", exact: true }).click();
  await expect(page).toHaveURL(/#\/games\/CUSA07211$/);
  expect(errors).toEqual([]);
});

test("a game that is only on the PS4: the buttons that need a copy are off", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, answers(true));
  await openScreen(page, "/games", "Games");
  await page.getByRole("button", { name: "Select", exact: true }).click();
  await page.getByRole("searchbox").first().fill("Media Player");
  const bar = page.getByTestId("games-selection");
  await bar.getByRole("button", { name: "Select all 1" }).click();
  await expect(bar).toContainText("1 selected");
  for (const name of ["Send to PS4…", "Convert", "Check copies"]) await expect(bar.getByRole("button", { name, exact: true })).toBeDisabled();
});

test("with the PS4 off, Games shows what was on it the last time", async ({ page }) => {
  const { allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  let off = false;
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/games") return off ? { status: 502, body: { error: "The PS4 does not answer.", reason: "helper_not_running" } } : GAMES;
    if (path === "/api/ps4/status" && off) return { status: 502, body: { error: "The PS4 does not answer.", reason: "helper_not_running" } };
    return undefined;
  });
  await openScreen(page, "/games", "Games");
  await expect(cards(page)).toHaveCount(3);
  off = true;
  await page.reload();
  await expect(page.getByTestId("games-last-seen")).toBeVisible();
  await expect(cards(page)).toHaveCount(3);
  await expect(page.getByTestId("games-grid")).toContainText("Game Two");
});

test("the marks on a game's picture never lie over each other on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 });
  await seedConsole(page);
  await mockEngine(page, answers(true));
  await openScreen(page, "/games", "Games");
  const cover = card(page, "Game One");
  // In the longest words they can hold.
  await cover.getByText("Duplicate", { exact: true }).evaluate((el) => (el.textContent = "Doppelt vorhanden"));
  const box = async (text: string) => (await cover.getByText(text, { exact: true }).boundingBox())!;
  const [ps4, dup, picture] = [await box("PS4"), await box("Doppelt vorhanden"), (await cover.boundingBox())!];
  const apart = ps4.x + ps4.width <= dup.x || ps4.y + ps4.height <= dup.y;
  expect(apart, JSON.stringify({ ps4, dup })).toBe(true);
  expect(dup.x + dup.width).toBeLessThanOrEqual(picture.x + picture.width);
});
