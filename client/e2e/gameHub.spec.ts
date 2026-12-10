// A game's page (/games/<title ID>) in a real browser, against the made-up engine
// (fixtures/engine.ts): what the PS4 has of it, what to install next, a game only on this computer,
// no PS4, and a page that could not load. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, INTERNAL_TEXT, bodyOf, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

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

/** Installed at 01.03, with update 01.05 on this computer. */
const INSTALLED = {
  title_id: "CUSA07211",
  name: "Game One",
  state: "update_available",
  installed: { version: "01.03", location: "internal", size: 30e9, add_ons: 1 },
  newest_version: "01.05",
  copies: [copy("/games/one.pkg"), copy("/games/one-u5.pkg", { kind: "update", version: "01.05", on_ps4: "newer", size: 12 })],
  add_ons: [],
  missing_add_ons: 0,
  size: 112,
  reclaimable: 0,
  install_next: ["/games/one-u5.pkg"],
  install_next_size: 12,
  ps4: true,
};

const heading = (page: import("@playwright/test").Page, name: string) =>
  page.getByRole("heading", { level: 1, name, exact: true });

test("an installed game shows its version on the PS4 and the update to install next", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => (path === "/api/collection/games/CUSA07211" ? { body: INSTALLED } : undefined));
  await page.goto("/#/games/CUSA07211");
  await expect(heading(page, "Game One")).toBeVisible();
  const hero = page.getByTestId("game-hero");
  await expect(hero.getByText("CUSA07211", { exact: true })).toBeVisible();
  await expect(hero.getByText("Installed on Living room (01.03)")).toBeVisible();
  await expect(page.getByText("To bring the PS4 up to the newest you have, install these (1,", { exact: false })).toBeVisible();
  await expect(page.getByRole("button", { name: "Install (1)" })).toBeVisible();
  await expect(page.getByText("Copies on this computer: 2")).toBeVisible();
  expect(asked).toContain("/api/collection/games/CUSA07211");
  expect(errors).toEqual([]);
});

test("a game only on this computer says it isn't on the PS4", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/collection/games/CUSA00002"
      ? {
          body: {
            title_id: "CUSA00002",
            name: "Game Two",
            state: "not_installed",
            newest_version: "01.00",
            copies: [],
            add_ons: [],
            missing_add_ons: 0,
            size: 0,
            reclaimable: 0,
            install_next: [],
            install_next_size: 0,
            ps4: true,
          },
        }
      : undefined,
  );
  await page.goto("/#/games/CUSA00002");
  await expect(heading(page, "Game Two")).toBeVisible();
  await expect(page.getByText("Not on Living room")).toBeVisible();
  await expect(page.getByText("This game isn't installed on the PS4.")).toBeVisible();
  await expect(page.getByText("No package of this game is in your folders.")).toBeVisible();
  await expect(page.getByText("No copies on this computer. This game is only on the PS4.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("with no PS4 the page says to add one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) =>
    path === "/api/collection/games/CUSA07211" ? { body: { ...INSTALLED, installed: undefined, ps4: false } } : undefined,
  );
  await page.goto("/#/games/CUSA07211");
  await expect(heading(page, "Game One")).toBeVisible();
  await expect(page.getByText("Add a PS4 to see what it has of each game and install what it lacks.")).toBeVisible();
  await expect(page.getByText("Add a PS4 to see what to install.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a PS4 whose games could not be read says so on the page", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/collection/games/CUSA07211"
      ? { body: { ...INSTALLED, installed: undefined, ps4: false, ps4_error: "helper not running" } }
      : undefined,
  );
  await page.goto("/#/games/CUSA07211");
  await expect(page.getByRole("alert")).toHaveText("Couldn't read the PS4's games, so they aren't compared: helper not running");
  expect(errors).toEqual([]);
});

test("a page that could not load is shown in plain words and retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/collection/games/CUSA07211" ? (fail ? INTERNAL : { body: INSTALLED }) : undefined));
  await page.goto("/#/games/CUSA07211");
  await expect(heading(page, "CUSA07211")).toBeVisible();
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(heading(page, "Game One")).toBeVisible();
  expect(errors).toEqual([]);
});

test("All games leads back to the Collection, and the captures link opens that game's", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/collection/games/CUSA07211" ? { body: INSTALLED } : undefined));
  await page.goto("/#/games/CUSA07211");
  await page.getByTestId("game-hero").getByRole("link", { name: "Screenshots & clips" }).click();
  await expect(heading(page, "Screenshots & clips")).toBeVisible();
  await expect(page).toHaveURL(/#\/captures/);
  await page.goBack();
  await page.getByRole("link", { name: "All games" }).click();
  await expect(page.getByRole("tab", { name: "Collection" })).toHaveAttribute("aria-selected", "true");
  expect(errors).toEqual([]);
});

const ADDON = copy("/games/dlc.pkg", { kind: "addon", version: "", on_ps4: "not_installed", content_id: "UP0000-CUSA07211_00-DLCTWO0000000000", title: "Costume pack" });
/** With one add-on on the PS4 and one only here. */
const WITH_ADDONS = {
  ...INSTALLED,
  copies: [...INSTALLED.copies, ADDON],
  add_ons: [
    { content_id: "UP0000-CUSA07211_00-DLCONE0000000000", title: "Extra map", owned: false, installed: true },
    { content_id: ADDON.content_id, title: "Costume pack", owned: true, installed: false },
  ],
};

test("an add-on follows its install: waiting, installing, then on the PS4 at once", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let status = "queued";
  // The PS4's games are never seen to change here: the row moves on the install's own word.
  const queue = () => ({
    items: [
      { id: "i1", kind: "install", addr: "192.0.2.10", console: "192.0.2.10", label: "dlc.pkg", status, phase: status === "running" ? "installing" : undefined, request: { src: ADDON.path }, info: {}, progress: {} },
    ],
    consoles: [],
  });
  let refreshed = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA07211") return { body: WITH_ADDONS };
    if (path === "/api/queue") return { body: queue() };
    if (path === "/api/ps4/games" && req.url().includes("refresh")) {
      refreshed = true;
      // The read that follows takes its time (a busy PS4): no answer, the row must not wait for it.
      return { status: 502, body: { error: "busy", reason: "busy" } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA07211?tab=addons");
  const missing = page.getByTestId("addons-missing");
  const there = page.getByTestId("addons-installed");
  await expect(missing.getByText("Costume pack")).toBeVisible();
  await expect(missing.getByText("Waiting", { exact: true })).toBeVisible();
  await expect(missing.getByRole("button", { name: /^Install/ })).toHaveCount(0);
  status = "running";
  await expect(missing.getByText("Installing", { exact: true })).toBeVisible();
  status = "done";
  await expect(there.getByText("Costume pack")).toBeVisible();
  await expect(missing).toHaveCount(0);
  expect(refreshed).toBe(true);
  expect(errors.filter((e) => !/502/.test(e))).toEqual([]);
});

test("an add-on is deleted from the PS4 after asking, only when the helper can", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let can = false;
  let gone: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA07211") return { body: gone ? { ...WITH_ADDONS, add_ons: WITH_ADDONS.add_ons.slice(1) } : WITH_ADDONS };
    if (path === "/api/ps4/addon/uninstall") {
      if (req.method() === "GET") return { body: { available: can } };
      gone = bodyOf(req);
      return { body: { ok: true } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA07211");
  await page.getByRole("tab", { name: "Add-ons" }).click();
  await expect(page).toHaveURL(/tab=addons/);
  const there = page.getByTestId("addons-installed");
  await expect(there.getByText("Extra map")).toBeVisible();
  await expect(there.getByRole("button", { name: "More for Extra map" })).toHaveCount(0);
  can = true;
  await page.reload();
  await there.getByRole("button", { name: "More for Extra map" }).click();
  await page.getByRole("menuitem", { name: "Delete from the PS4" }).click();
  const ask = page.getByRole("alertdialog", { name: "Delete Extra map from the PS4?" });
  await ask.getByRole("button", { name: "Delete from the PS4" }).click();
  await expect(page.getByText("Extra map was deleted from the PS4.")).toBeVisible();
  await expect(there).toHaveCount(0);
  expect(gone).toMatchObject({ addr: "192.0.2.10", title_id: "CUSA07211", content_id: "UP0000-CUSA07211_00-DLCONE0000000000" });
  expect(errors).toEqual([]);
});

test("the Updates tab lists the game's updates only", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/collection/games/CUSA07211" ? { body: WITH_ADDONS } : undefined));
  await page.goto("/#/games/CUSA07211?tab=updates");
  const panel = page.getByRole("tabpanel");
  await expect(panel.getByText("one-u5.pkg")).toBeVisible();
  await expect(panel.getByText("one.pkg", { exact: true })).toHaveCount(0);
  await expect(panel.getByRole("button", { name: /^Install/ })).toBeVisible();
  expect(errors).toEqual([]);
});
