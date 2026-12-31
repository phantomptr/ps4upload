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
  const next = page.getByTestId("game-next-step");
  await expect(next).toContainText("Update 01.05 is on this computer; Living room does not have it yet.");
  await expect(next.getByRole("button", { name: "Install (1)" })).toBeVisible();
  // The PS4's own row says the same, and the card below what it has.
  await expect(page.getByTestId("game-console-192.0.2.10")).toContainText("Installed · v01.03");
  await expect(page.getByTestId("game-on-this-ps4")).toContainText("Internal storage");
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
  await expect(page.getByTestId("game-summary")).toHaveText("Not on Living room");
  await expect(page.getByTestId("game-console-192.0.2.10")).toContainText("Not installed");
  await expect(page.getByTestId("game-on-this-ps4")).toHaveCount(0);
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
  await expect(page.getByText("Add a console under Connection to see whether it has this game.")).toBeVisible();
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

test("Back leads where the page was opened from, and the captures link opens that game's", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/collection/games/CUSA07211" ? { body: INSTALLED } : undefined));
  await page.goto("/#/games/CUSA07211");
  await page.getByTestId("game-hero").getByRole("button", { name: "Screenshots & Clips" }).click();
  await expect(heading(page, "Screenshots & Clips")).toBeVisible();
  await expect(page).toHaveURL(/#\/captures/);
  await page.goBack();
  await page.getByTestId("game-back").click();
  await expect(heading(page, "Games")).toBeVisible();
  expect(errors).toEqual([]);
});

test("Uninstall asks first, then asks the engine and reads the list again", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let removed: Record<string, unknown> | null = null;
  let refreshed = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA07211") return { body: INSTALLED };
    if (path === "/api/ps4/uninstall") {
      removed = bodyOf(req);
      return { body: { ok: true } };
    }
    if (path === "/api/ps4/games" && new URL(req.url()).searchParams.get("refresh") === "1") refreshed = true;
    return undefined;
  });
  await page.goto("/#/games/CUSA07211");
  await page.getByTestId("game-on-this-ps4").getByRole("button", { name: "Uninstall" }).click();
  const ask = page.getByRole("alertdialog", { name: "Uninstall Game One?" });
  await expect(ask).toContainText("This removes the game, its update and add-ons from the PS4. Save data stays.");
  expect(removed).toBeNull();
  await ask.getByRole("button", { name: "Uninstall" }).click();
  await expect.poll(() => refreshed).toBe(true);
  expect(removed).toMatchObject({ addr: "192.0.2.10", title_id: "CUSA07211", what: "game" });
  expect(errors).toEqual([]);
});

test("a copy goes to the trash after asking, and a damaged one says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let removed: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA07211") return { body: INSTALLED };
    if (path === "/api/collection/check")
      return {
        body: {
          checks: [
            { path: "/games/one.pkg", state: "problems", method: "package", problems: [{ kind: "truncated", error: "short" }], damage: { kind: "truncated", bytes_have: 50, bytes_need: 100 } },
          ],
        },
      };
    if (path === "/api/collection/copies/remove") {
      removed = bodyOf(req);
      return { body: { mode: "trash", removed: ["/games/one-u5.pkg"], failed: [], freed: 12 } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA07211");
  await expect(page.getByTestId("copy-check")).toContainText("This file is cut short");
  await page.getByRole("button", { name: "More for one-u5.pkg" }).click();
  await page.getByRole("menuitem", { name: "Move to Trash" }).click();
  const ask = page.getByTestId("confirm-dialog");
  await expect(page.getByRole("alertdialog", { name: /one-u5\.pkg/ })).toBeVisible();
  expect(removed).toBeNull();
  await ask.getByRole("button", { name: "Move to Trash" }).click();
  await expect(page.getByText("Moved 1 to the Trash")).toBeVisible();
  expect(removed).toMatchObject({ paths: ["/games/one-u5.pkg"], for_good: false });
  expect(errors).toEqual([]);
});

test("Rename… gives a copy the suggested name, and a taken name is refused in the dialog", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  // The taken name's refusal, logged by the browser.
  allow(/status of 409/);
  await seedConsole(page);
  const SUGGESTED = "Game One [CUSA07211] [v01.00] [Game]";
  let title = INSTALLED;
  const renames: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA07211") return { body: title };
    if (path === "/api/collection/rename" && req.method() === "GET")
      return {
        body: { path: "/games/one.pkg", name: "one.pkg", stem: "one", extension: ".pkg", folder: false, files: ["one.pkg"], canonical: SUGGESTED, max_chars: 120 },
      };
    if (path === "/api/collection/rename") {
      const b = bodyOf(req);
      if (b.name === "Taken") return { status: 409, body: { error: "Taken.pkg is already in that folder", reason: "exists", code: "exists" } };
      renames.push(b);
      const name = `${String(b.name)}.pkg`;
      title = { ...INSTALLED, copies: [copy(`/games/${name}`), INSTALLED.copies[1]] };
      return { body: { path: `/games/${name}`, name, files: [name], changed: true } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA07211");
  await page.getByRole("button", { name: "More for one.pkg" }).click();
  await page.getByRole("menuitem", { name: "Rename…" }).click();
  const dialog = page.getByRole("dialog", { name: "Rename “one.pkg”" });
  const input = dialog.getByTestId("rename-copy-input");
  await expect(input).toHaveValue("one");
  await expect(dialog).toContainText(`${SUGGESTED}.pkg`);
  // Off until the name changes.
  await expect(dialog.getByTestId("rename-copy-go")).toBeDisabled();
  await input.fill("Taken");
  await input.press("Enter");
  await expect(dialog.getByTestId("rename-copy-error")).toContainText("already has this name");
  expect(renames).toEqual([]);
  await dialog.getByTestId("rename-copy-canonical").click();
  await expect(input).toHaveValue(SUGGESTED);
  await expect(dialog.getByTestId("rename-copy-canonical")).toHaveText("Chosen");
  await dialog.getByTestId("rename-copy-go").click();
  await expect(dialog).toHaveCount(0);
  expect(renames).toEqual([{ path: "/games/one.pkg", name: SUGGESTED }]);
  await expect(page.getByText(`${SUGGESTED}.pkg`, { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Something wrong? names the likely reason", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/collection/games/CUSA07211") return { body: INSTALLED };
    if (path === "/api/ps4/games") return { body: { games: [{ title_id: "CUSA07211", name: "Game One", version: "01.03", kind: "game", size: 1 }] } };
    if (path === "/api/ps4/health/scan")
      return { body: { findings: [{ id: "broken_entry:CUSA07211", kind: "broken_entry", severity: "warn", title_id: "CUSA07211", message: "", fix: "uninstall" }] } };
    return undefined;
  });
  await page.goto("/#/games/CUSA07211");
  await page.getByTestId("game-doctor-run").click();
  await expect(page.getByTestId("doctor-files")).toHaveAttribute("data-status", "problem");
  await expect(page.getByTestId("doctor-files")).toContainText("their files are gone");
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

for (const has of ["no saves of it", "not answering", "no PS4 at all"] as const)
  test(`the Saves tab shows this game's backups, with ${has}`, async ({ page }) => {
    const { allow } = watchErrors(page);
    allow(/status of 502/);
    if (has !== "no PS4 at all") await seedConsole(page);
    const row = (id: string) => ({ title_id: id, folder: `/b/${id}/20261208-093000`, created: "20261208-093000", users: ["10c8cf6e"], files: 2, bytes: 10 });
    await mockEngine(page, (path, req) => {
      if (path === "/api/collection/games/CUSA07211") return { body: INSTALLED };
      if (path === "/api/ps4/saves") return has === "not answering" ? { status: 502, body: { error: "no answer", reason: "unreachable" } } : { body: { titles: [] } };
      if (path === "/api/ps4/saves/backups") {
        const only = new URL(req.url()).searchParams.get("title_id");
        return { body: { dir: "/b", backups: ["CUSA07211", "CUSA00002"].filter((id) => !only || id === only).map(row) } };
      }
      return undefined;
    });
    await page.goto("/#/games/CUSA07211?tab=saves");
    await expect(heading(page, "Game One")).toBeVisible();
    if (!(await page.getByRole("button", { name: "Versions (1)" }).isVisible())) await page.getByRole("tab", { name: "Saves" }).click();
    await page.getByRole("button", { name: "Versions (1)" }).click();
    await expect(page.getByRole("dialog", { name: "Backups of" })).toContainText("/b/CUSA07211/20261208-093000");
  });

test("an update that is in no watched folder: picked on the Updates tab, checked, then installed the usual way", async ({ page }) => {
  await seedConsole(page);
  const listed: unknown[] = [];
  const pkg: Record<string, object> = {
    "/dl/other.pkg": { path: "/dl/other.pkg", title_id: "CUSA00002", title: "Game Two", kind: "update", version: "01.05", on_ps4: "newer", ps4: true },
    "/dl/one-u5.pkg": { path: "/dl/one-u5.pkg", title_id: "CUSA07211", title: "Game One", kind: "update", version: "01.05", on_ps4: "newer", ps4: true, installed_version: "01.03" },
  };
  await mockEngine(page, (path, req) => {
    const q = new URL(req.url()).searchParams;
    if (path === "/api/collection/games/CUSA07211") return { body: { ...INSTALLED, copies: [], install_next: [] } };
    if (path === "/api/local/roots") return { body: { roots: [{ path: "/dl", name: "Downloads", kind: "home" }] } };
    if (path === "/api/local/list" || path === "/api/local/dir") return { body: { path: "/dl", parent: null, entries: [{ name: "other.pkg", kind: "file", size: 1 }, { name: "one-u5.pkg", kind: "file", size: 1 }] } };
    if (path === "/api/library/package") return { body: pkg[q.get("path") ?? ""] ?? {} };
    if (path === "/api/queue" && req.method() === "POST") {
      listed.push(bodyOf(req));
      return { body: { id: "q1", addr: "192.0.2.10", kind: "install", status: "queued", request: {} } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA07211?tab=updates");
  const pick = page.getByTestId("game-pick-package");
  await expect(pick).toBeVisible();
  const choose = async (name: string) => {
    await pick.getByRole("button", { name: "Choose a package file…" }).click();
    await page.getByRole("dialog").getByRole("button", { name }).click();
    const go = page.getByRole("dialog").getByRole("button", { name: /^(Choose|Pick|Use)/ });
    if (await go.isVisible()) await go.click();
  };
  await choose("other.pkg");
  await expect(pick.getByRole("alert")).toHaveText("That file is for another game: Game Two · CUSA00002. Nothing was added.");
  expect(listed).toEqual([]);
  await choose("one-u5.pkg");
  await expect(pick.getByRole("alert")).toHaveCount(0);
  // The checks before any install, then the list.
  const before = page.getByRole("dialog", { name: "Before installing" });
  await before.getByRole("button", { name: "Add", exact: true }).click();
  await expect.poll(() => JSON.stringify(listed)).toContain("/dl/one-u5.pkg");
});

test("the page says where the game is stored, and opens it in Files", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await seedConsole(page);
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA07211") return { body: INSTALLED };
    if (path === "/api/ps4/fs/list") {
      const at = new URL(req.url()).searchParams.get("path");
      const name = at === "/user/app/CUSA07211" ? "app.pkg" : at === "/user/patch/CUSA07211" ? "patch.pkg" : null;
      return { body: { path: at, entries: name ? [{ name, kind: "file", size: 5, mtime: 1 }] : [], more: false } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA07211");
  const rows = page.getByTestId("game-locations").getByRole("listitem");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText("Internal storage · Game");
  await expect(rows.nth(0)).toContainText("/user/app/CUSA07211/app.pkg");
  await expect(rows.nth(1)).toContainText("/user/patch/CUSA07211/patch.pkg");
  // A long path pushes no button off a phone's screen.
  for (const b of await rows.getByRole("button").all()) {
    const box = (await b.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(390);
  }
  await rows.nth(0).getByRole("button", { name: /^Show in Files/ }).click();
  await expect(page).toHaveURL(/\/files\?path=%2Fuser%2Fapp%2FCUSA07211/);
});

test("Clean Up on a game's page shows and deletes only that game's leftovers, after asking", async ({ page }) => {
  await seedConsole(page);
  const MINE = "/data/pkg/one.pkg";
  const sent: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA07211") return { body: INSTALLED };
    if (path === "/api/ps4/cleanup/scan")
      return {
        body: {
          id: "1",
          state: "done",
          path: "/data",
          items: [
            { path: MINE, kind: "package", size: 4096, mtime: 1, title_id: "CUSA07211" },
            { path: "/data/pkg/two.pkg", kind: "package", size: 4096, mtime: 1, title_id: "CUSA00002" },
            { path: "/data/pkg/unknown.pkg", kind: "package", size: 1024, mtime: 1 },
          ],
          total_bytes: 9216,
        },
      };
    if (path === "/api/ps4/jobs") return { body: { jobs: [{ id: "d1", kind: "delete", state: "done", done: 1, total: 1 }] } };
    if (path === "/api/ps4/cleanup/delete") {
      sent.push(bodyOf(req));
      return { body: { jobs: [{ path: MINE, job: "d1" }], refused: [] } };
    }
    return undefined;
  });
  await page.goto("/#/games/CUSA07211");
  const card = page.getByTestId("game-leftovers");
  await card.getByRole("button", { name: "Look for leftovers" }).click();
  const box = card.getByRole("checkbox");
  await expect(box).toHaveCount(1);
  await expect(box).not.toBeChecked();
  await expect(card).toContainText("Leftovers whose game isn't known for certain: 1 (1.00 KiB).");
  await expect(card).not.toContainText("two.pkg");
  await box.check();
  await card.getByRole("button", { name: /^Delete 1 \(/ }).click();
  await expect(page.getByTestId("leftovers-asked")).toContainText(MINE);
  await expect(page.getByTestId("leftovers-asked")).toContainText("4.00 KiB");
  expect(sent).toEqual([]);
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(card.getByText(/^Deleted 1: /)).toBeVisible();
  expect(sent).toEqual([{ addr: "192.0.2.10", paths: [MINE] }]);
  await expect(card.getByRole("checkbox")).toHaveCount(0);
});
