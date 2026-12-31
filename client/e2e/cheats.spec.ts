// Cheats in a real browser, against the made-up engine (fixtures/engine.ts): the games with cheat
// or patch files, the filter and search, no GoldHEN folder, adding a file by its path (and a name
// GoldHEN would not read), and a list that could not be read. No engine runs and no PS4 is
// contacted.
import { expect, test, type Page } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const CHEATS = {
  body: {
    goldhen: true,
    games: [
      {
        title_id: "CUSA07211",
        name: "Game One",
        version: "01.03",
        cheats: [
          { file: "CUSA07211_01.03.json", format: "json", version: "01.03", matches: true },
          { file: "CUSA07211_01.00.json", format: "json", version: "01.00", matches: false },
        ],
        patch: false,
      },
      { title_id: "CUSA00002", name: "Game Two", version: "01.00", cheats: [], patch: true },
    ],
  },
};

test("Cheats asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/cheats", "Cheats");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("the games with cheats or patches are listed with what each has", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/cheats" ? CHEATS : undefined));
  await openScreen(page, "/cheats", "Cheats");
  await expect(page.getByTestId("cheats-steps").getByRole("listitem")).toHaveCount(3);
  await expect(page.getByText("Games with cheats or patches: 2")).toBeVisible();
  await expect(page.getByText("Cheats for this version")).toBeVisible();
  await expect(page.getByText("Patch", { exact: true })).toBeVisible();
  await page.getByText("Show the files").first().click();
  await expect(page.getByText("CUSA07211_01.03.json")).toBeVisible();
  await expect(page.getByText("For the installed version")).toBeVisible();
  await expect(page.getByText("For version 01.00")).toBeVisible();
  expect(errors).toEqual([]);
});

test("the filter keeps the patches, and a search with no match says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/cheats" ? CHEATS : undefined));
  await openScreen(page, "/cheats", "Cheats");
  const games = page.locator("li").filter({ hasText: "CUSA" });
  await page.getByRole("combobox", { name: "Show" }).selectOption("patch");
  await expect(page.getByText("Game Two", { exact: true })).toBeVisible();
  await expect(page.getByText("Game One", { exact: true })).toHaveCount(0);
  await page.getByRole("combobox", { name: "Show" }).selectOption("all");
  await page.getByPlaceholder("Search by name or title ID").fill("CUSA99999");
  await expect(page.getByText("No game matches the search or filter.")).toBeVisible();
  await expect(games).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("no GoldHEN folder, and no files yet, are each said so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let goldhen = false;
  await mockEngine(page, (path) => (path === "/api/ps4/cheats" ? { body: { goldhen, games: [] } } : undefined));
  await openScreen(page, "/cheats", "Cheats");
  await expect(page.getByText("GoldHEN's folder was not found on this PS4.")).toBeVisible();
  goldhen = true;
  await page.getByRole("button", { name: "Refresh" }).last().click();
  await expect(page.getByText("None of your installed games has a cheat or patch file yet.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a cheat file is added by its path and the copy is followed to the end", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let added: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/cheats") return CHEATS;
    if (path === "/api/ps4/cheats/add") {
      added = bodyOf(req);
      return { body: { id: "t7", dest: "/data/GoldHEN/cheats/json", title_id: "CUSA07211", version: "01.03", format: "json" } };
    }
    if (path === "/api/transfers")
      return { body: { transfers: [{ id: "t7", addr: "192.0.2.10", src: "x", dest: "y", state: "done", bytes_done: 1, bytes_total: 1 }] } };
    return undefined;
  });
  await openScreen(page, "/cheats", "Cheats");
  await page.getByPlaceholder("Full path of a cheat or patch file").fill("/pc/CUSA07211_01.03.json");
  await page.getByRole("button", { name: "Add", exact: true }).first().click();
  await expect(page.getByText("Added to /data/GoldHEN/cheats/json")).toBeVisible();
  expect(added).toMatchObject({ addr: "192.0.2.10", src: "/pc/CUSA07211_01.03.json" });
  expect(errors).toEqual([]);
});

test("a file GoldHEN would not read is refused with how to name it", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 400/);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/cheats/add" ? { status: 400, body: { error: "bad name", reason: "bad_name" } } : undefined,
  );
  await openScreen(page, "/cheats", "Cheats");
  await page.getByPlaceholder("Full path of a cheat or patch file").fill("/pc/mycheats.json");
  await page.getByRole("button", { name: "Add", exact: true }).first().click();
  await expect(page.getByRole("alert").filter({ hasText: "GoldHEN does not read a file with this name." })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a list that could not be read is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/cheats" ? (fail ? INTERNAL : CHEATS) : undefined));
  await openScreen(page, "/cheats", "Cheats");
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByText("Games with cheats or patches: 2")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a game's cheats are removed once the question is answered, and its patch stays", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let removed: unknown = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/cheats") return removed ? { body: { goldhen: true, games: CHEATS.body.games.slice(1) } } : CHEATS;
    if (path === "/api/ps4/cheats/remove") {
      removed = bodyOf(req);
      return { body: { ok: true, removed: [] } };
    }
    return undefined;
  });
  await openScreen(page, "/cheats", "Cheats");
  // Nothing to remove for a game with only a patch.
  await expect(page.getByRole("button", { name: "Remove: Game Two" })).toHaveCount(0);
  await page.getByRole("button", { name: "Remove: Game One" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog.getByText("CUSA07211_01.00.json")).toBeVisible();
  expect(removed).toBeNull();
  await dialog.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(page.getByText("Game One", { exact: true })).toHaveCount(0);
  expect(removed).toMatchObject({ title_id: "CUSA07211" });
  expect(errors).toEqual([]);
});

test("a PS4 with only nexHEN is not told that GoldHEN's folder is missing", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/cheats" ? { body: { goldhen: false, nexhen: true, games: [] } } : undefined,
  );
  await openScreen(page, "/cheats", "Cheats");
  await expect(page.getByText("None of your installed games has a cheat or patch file yet.")).toBeVisible();
  await expect(page.getByText("GoldHEN's folder was not found on this PS4.")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a game's cheats are switched while it runs, and one that doesn't match says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let running = false;
  let on = false;
  let asked: Record<string, unknown> | null = null;
  const mod = (id: string, name: string, more = {}) => ({ id, name, desc: "", type: "checkbox", on: false, other_version: false, ...more });
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/cheats") return CHEATS;
    if (path === "/api/ps4/cheats/status")
      return {
        body: { supported: true, enabled: on, game_running: running, game_title_id: running ? "CUSA07211" : "", game_pid: running ? 80 : 0, held: false },
      };
    if (path === "/api/ps4/cheats/get")
      return {
        body: {
          title_id: "CUSA07211",
          mods: [
            mod("CUSA07211_01.03.json#0", "Full health", on ? { on, applied: "applied" } : {}),
            mod("CUSA07211_01.03.json#1", "More money"),
            mod("CUSA07211_01.00.json#0", "Old one", { other_version: true }),
          ],
        },
      };
    if (path === "/api/ps4/cheats/toggle") {
      asked = bodyOf(req);
      if (asked?.id === "CUSA07211_01.03.json#1") return { status: 409, body: { error: "no", reason: "mismatch" } };
      on = asked?.on === true;
      return { body: { ok: true, changed: 1 } };
    }
    return undefined;
  });
  await openScreen(page, "/cheats", "Cheats");
  await page.getByTestId("cheats-switches").locator("summary").click();
  await expect(page.getByTestId("cheats-start-game")).toBeVisible();
  await expect(page.getByTestId("cheat-0")).toBeDisabled();

  // The game starts: the screen sees it by itself.
  running = true;
  await expect(page.getByTestId("cheat-0")).toBeEnabled({ timeout: 10_000 });
  await expect(page.getByTestId("cheat-2")).toBeDisabled();
  await page.getByTestId("cheat-0").click();
  await expect(page.getByText("Applied ✓")).toBeVisible();
  await expect(page.getByTestId("cheat-0")).toBeChecked();
  await expect(page.getByTestId("cheat-switches").getByText("Cheat engine is on")).toBeVisible();
  // The page says what is being played, and that game comes first.
  await expect(page.getByTestId("cheat-engine-bar").getByText("Now playing")).toBeVisible({ timeout: 10_000 });
  expect(asked).toMatchObject({ title_id: "CUSA07211", id: "CUSA07211_01.03.json#0", on: true });

  await page.getByTestId("cheat-1").click();
  await expect(page.getByText("This cheat doesn't match your game, so nothing was changed.")).toBeVisible();
  await expect(page.getByTestId("cheat-1")).not.toBeChecked();
  expect(errors.filter((e) => !e.includes("409"))).toEqual([]);
});

const A = "CUSA07211_01.03.json";
const B = "CUSA07211_01.03_2.shn";
const LONG = "Infinite health, stamina and spell uses for the whole party, also in every downloadable chapter";

/** A game with two cheat files: "More money" of the second is on. What was asked to be removed. */
async function twoFiles(page: Page, opts: { refuse?: boolean } = {}) {
  const removed: unknown[] = [];
  let files = [A, B];
  const mods = [
    { file: A, id: `${A}#0`, name: "Full health", on: false },
    { file: A, id: `${A}#1`, name: LONG, on: false },
    { file: B, id: `${B}#0`, name: "More money", on: true, applied: "applied" },
  ];
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/cheats") {
      const cheats = files.map((file) => ({ file, format: "json", version: "01.03", matches: true }));
      return { body: { goldhen: true, games: [{ ...CHEATS.body.games[0], cheats }] } };
    }
    if (path === "/api/ps4/cheats/status")
      return { body: { supported: true, enabled: true, game_running: true, game_title_id: "CUSA07211", game_pid: 80, held: false } };
    if (path === "/api/ps4/cheats/get")
      return { body: { mods: mods.filter((m) => files.includes(m.file)).map((m) => ({ desc: "", type: "checkbox", other_version: false, ...m })) } };
    if (path === "/api/ps4/cheats/remove") {
      if (opts.refuse) return { status: 409, body: { error: "on", reason: "cheats_on" } };
      const b = bodyOf(req);
      removed.push(b);
      files = files.filter((f) => f !== b.file);
      return { body: { ok: true, removed: [] } };
    }
    return undefined;
  });
  await openScreen(page, "/cheats", "Cheats");
  await page.getByTestId("cheats-switches").locator("summary").click();
  await expect(page.locator("[data-cheat-file]")).toHaveCount(2);
  return removed;
}

const fileGroup = (page: Page, name: string) => page.locator(`[data-cheat-file="${name}"]`);

test("one cheat file goes after a question that names it, and the other file's switches stay", async ({ page }) => {
  const { errors } = watchErrors(page);
  const removed = await twoFiles(page);
  await expect(fileGroup(page, A).getByRole("checkbox")).toHaveCount(2);
  await fileGroup(page, A).getByRole("button", { name: `Remove: ${A}` }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog.getByText(`Remove ${A}?`)).toBeVisible();
  expect(removed).toEqual([]);
  await dialog.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(fileGroup(page, A)).toHaveCount(0);
  await expect(fileGroup(page, B).getByRole("checkbox")).toBeChecked();
  expect(removed).toEqual([{ addr: "192.0.2.10", title_id: "CUSA07211", file: A }]);
  expect(errors).toEqual([]);
});

test("a cheat file whose cheats are on in the running game stays, and says what to do", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 409/);
  const removed = await twoFiles(page, { refuse: true });
  await fileGroup(page, B).getByRole("button", { name: `Remove: ${B}` }).click();
  await expect(page.getByText(`Cheats of ${B} are on. Switch them off first, or close the game.`)).toBeVisible();
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  // Switched on elsewhere meanwhile: the engine says so.
  await fileGroup(page, A).getByRole("button", { name: `Remove: ${A}` }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click();
  await expect(page.getByText(`Cheats of ${A} are on. Switch them off first, or close the game.`)).toBeVisible();
  await expect(page.locator("[data-cheat-file]")).toHaveCount(2);
  expect(removed).toEqual([]);
  expect(errors).toEqual([]);
});

test("on a phone nothing of a game's cheats runs past the edge", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 });
  await twoFiles(page);
  for (const width of [320, 360, 430]) {
    await page.setViewportSize({ width, height: 800 });
    const m = await page.evaluate(() => ({
      page: document.documentElement.scrollWidth,
      out: [...document.querySelectorAll("main button, main summary, [data-cheat-file] span, [data-cheat-file] input")]
        .filter((e) => e.getClientRects().length > 0)
        .filter((e) => e.getBoundingClientRect().right > innerWidth + 1 || e.getBoundingClientRect().left < -1)
        .map((e) => e.textContent),
    }));
    expect.soft(m, `${width} px`).toEqual({ page: width, out: [] });
  }
});
