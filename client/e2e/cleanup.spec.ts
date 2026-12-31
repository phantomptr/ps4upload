// Cleanup in a real browser, against the made-up engine (fixtures/engine.ts): leftovers in the
// data folder are found, picked and deleted after asking. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import {
  FAILED_500,
  INTERNAL,
  INTERNAL_TEXT,
  bodyOf,
  mockEngine,
  openScreen,
  seedConsole,
  watchErrors,
} from "./fixtures/engine";

test("Cleanup asks for a PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/cleanup", "Clean Up");
  await expect(page.getByText("Add a PS4 on the Connection screen first.")).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: "Open Connection" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Consoles", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Cleanup says what to press before a look, then lists the leftovers by kind", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/cleanup", "Clean Up");
  await expect(page.getByText("Press Look for leftovers to find files the PS4 no longer needs.")).toBeVisible();
  // Nothing picked: no button that would delete nothing.
  await expect(page.getByRole("button", { name: /^Delete \d/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await expect(page.getByRole("region", { name: "Package files" })).toContainText("game.pkg");
  await expect(page.getByRole("region", { name: "Empty folders" })).toContainText("/data/empty");
  await expect(page.getByRole("button", { name: "Look again" })).toBeVisible();
  expect(asked).toContain("/api/ps4/cleanup/scan");
  expect(errors).toEqual([]);
});

test("Cleanup deletes the picked leftovers after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/jobs") return { body: { jobs: [{ id: "d1", kind: "delete", state: "done", done: 1, total: 1 }] } };
    if (path === "/api/ps4/cleanup/delete") {
      sent = bodyOf(req);
      return { body: { jobs: [{ path: "/data/pkg/game.pkg", job: "d1" }], refused: [] } };
    }
    return undefined;
  });
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  const packages = page.getByRole("region", { name: "Package files" });
  await packages.getByRole("button", { name: "Select all" }).click();
  await expect(packages.getByRole("button", { name: "Select none" })).toBeVisible();
  await page.getByRole("button", { name: /^Delete 1 \(/ }).click();
  const dialog = page.getByRole("dialog", { name: "Delete 1 items?" });
  await expect(dialog.getByText("This can't be undone.", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText(/^Deleted 1: .* freed$/)).toBeVisible();
  expect(sent).toMatchObject({ addr: "192.0.2.10", paths: ["/data/pkg/game.pkg"] });
  // The deleted file leaves the list; the empty folder stays.
  await expect(page.getByRole("region", { name: "Package files" })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Empty folders" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the leftovers can be listed by game, with those of no certain game last", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/games")
      return { body: { games: [{ title_id: "CUSA00001", name: "Game One", version: "01.00", size: 1, location: "internal", kind: "game" }] } };
    if (path === "/api/ps4/cleanup/scan")
      return {
        body: {
          id: "g1",
          state: "done",
          path: "/data",
          items: [
            { path: "/data/pkg/unknown.pkg", kind: "package", size: 9000, mtime: 1 },
            { path: "/data/pkg/a.pkg", kind: "package", size: 10, mtime: 1, title_id: "CUSA00001" },
          ],
          total_bytes: 9010,
        },
      };
    return undefined;
  });
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await page.getByRole("radio", { name: "By game" }).click();
  await expect(page.getByRole("region", { name: "Game One" })).toContainText("/data/pkg/a.pkg");
  const other = page.getByRole("region", { name: "Other: game not known for certain" });
  await expect(other).toContainText("/data/pkg/unknown.pkg");
  await expect(page.getByRole("checkbox", { checked: true })).toHaveCount(0);
});

test("Cancel in the delete question deletes nothing", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await page.getByRole("region", { name: "Empty folders" }).getByRole("checkbox").check();
  await page.getByRole("button", { name: /^Delete 1 \(/ }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(asked).not.toContain("/api/ps4/cleanup/delete");
  expect(errors).toEqual([]);
});

test("Cleanup says so when there is nothing to clean up", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/cleanup/scan"
      ? {
          body: {
            id: "e1",
            kind: "cleanup",
            path: "/data",
            state: "done",
            dirs_scanned: 1,
            files: 0,
            bytes: 0,
            skipped: 0,
            elapsed_ms: 5,
            items: [],
            total_bytes: 0,
          },
        }
      : undefined,
  );
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await expect(page.getByText("Nothing to clean up: no leftovers in the data folder.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a failed look is shown in plain words and can be retried", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  let fail = true;
  await mockEngine(page, (path) => (path === "/api/ps4/cleanup/scan" && fail ? INTERNAL : undefined));
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await expect(page.getByRole("alert").filter({ hasText: INTERNAL_TEXT })).toBeVisible();
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByRole("region", { name: "Package files" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Make room plans leftovers and games with a copy, and removes them after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const GIB = 1024 ** 3;
  const gone: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/volumes")
      return { body: { volumes: [{ path: "/user", fs: "ufs", total: 500 * GIB, free: 2 * GIB, writable: true }] } };
    if (path === "/api/ps4/packages") return { body: { packages: [], truncated: false } };
    if (path === "/api/ps4/apps/running") return { body: { running: false } };
    if (path === "/api/ps4/games")
      return {
        body: {
          games: [
            { title_id: "CUSA00001", name: "Has a copy", size: 40 * GIB, location: "internal", kind: "game" },
            { title_id: "CUSA00002", name: "No copy", size: 90 * GIB, location: "internal", kind: "game" },
          ],
        },
      };
    if (path === "/api/collection/library")
      return {
        body: {
          folders: [],
          titles: [{ title_id: "CUSA00001", name: "Has a copy", state: "installed", copies: [{ path: "/g/a.pkg", kind: "game", origin: "folder" }] }],
          unreadable: [],
        },
      };
    if (path === "/api/ps4/uninstall") {
      gone.push(bodyOf(req));
      return { body: { ok: true } };
    }
    return undefined;
  });
  await page.goto(`/#/cleanup?plan=1&need=${30 * GIB}`);
  const planner = page.getByTestId("space-planner");
  await expect(planner.getByLabel("Size (GiB)")).toHaveValue("30");
  await planner.getByRole("button", { name: "Plan", exact: true }).click();
  // Only the game the Collection has a copy of is offered.
  await expect(planner.getByRole("checkbox", { name: "Has a copy" })).toBeChecked();
  await expect(planner.getByText("No copy")).toHaveCount(0);
  await planner.getByRole("button", { name: "Do it" }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("Uninstall Has a copy");
  expect(gone).toEqual([]);
  await ask.getByRole("button", { name: "Do it" }).click();
  await expect.poll(() => gone).toEqual([{ addr: "192.0.2.10", title_id: "CUSA00001", what: "game" }]);
  expect(errors).toEqual([]);
});

test("the update of an installed game is removed only when picked and confirmed", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const gone: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/games")
      return { body: { games: [{ title_id: "CUSA00001", name: "Patched", version: "01.04", size: 1, location: "internal", kind: "game" }] } };
    if (path === "/api/ps4/fs/list") {
      const at = new URL(req.url()).searchParams.get("path");
      const entries =
        at === "/user/patch"
          ? [{ name: "CUSA00001", kind: "dir", size: 0, mtime: 1 }]
          : at === "/user/patch/CUSA00001"
            ? [{ name: "patch.pkg", kind: "file", size: 5 << 20, mtime: 1 }]
            : [];
      return { body: { path: at, entries, more: false } };
    }
    if (path === "/api/ps4/uninstall") {
      gone.push(bodyOf(req));
      return { body: { ok: true } };
    }
    return undefined;
  });
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  const updates = page.getByRole("region", { name: "Updates of installed games" });
  const box = updates.getByRole("checkbox", { name: /Patched/ });
  await expect(box).not.toBeChecked();
  await box.check();
  await updates.getByRole("button", { name: /^Remove/ }).click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("go back to their base version");
  await ask.getByRole("button", { name: /^Remove/ }).click();
  await expect.poll(() => gone).toEqual([{ addr: "192.0.2.10", title_id: "CUSA00001", what: "patch" }]);
  await expect(updates.getByRole("checkbox")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a plan that falls short leads to the installed games, largest first", async ({ page }) => {
  await seedConsole(page);
  const games = [
    { title_id: "CUSA00001", name: "Small", version: "01.00", kind: "game", size: 1e9, location: "internal" },
    { title_id: "CUSA00002", name: "Huge", version: "01.00", kind: "game", size: 90e9, location: "internal" },
  ];
  await mockEngine(page, (path) => (path === "/api/ps4/games" ? { body: { games } } : undefined));
  await page.goto(`/#/cleanup?plan=1&need=${900 * 1024 ** 3}`);
  await page.getByTestId("space-planner").getByRole("button", { name: "Plan", exact: true }).click();
  await page.getByTestId("plan-other-games").click();
  await expect(page.getByRole("heading", { level: 1, name: "Games" })).toBeVisible();
  await expect(page.getByTestId("games-grid").getByRole("article").or(page.getByTestId("games-grid").locator("> *")).first()).toContainText("Huge");
});

test("a file that can't be deleted is named, and the others after it are followed all the same", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/jobs")
      return {
        body: {
          jobs: [
            { id: "d1", kind: "delete", state: "failed", error: "read-only", done: 0, total: 1 },
            { id: "d2", kind: "delete", state: "done", done: 1, total: 1 },
          ],
        },
      };
    if (path === "/api/ps4/cleanup/delete")
      return { body: { jobs: [{ path: "/data/pkg/game.pkg", job: "d1" }, { path: "/data/empty", job: "d2" }], refused: [] } };
    return undefined;
  });
  await openScreen(page, "/cleanup", "Clean Up");
  await page.getByRole("button", { name: "Look for leftovers" }).click();
  await page.getByRole("region", { name: "Package files" }).getByRole("checkbox").first().check();
  await page.getByRole("region", { name: "Empty folders" }).getByRole("checkbox").first().check();
  await page.getByRole("button", { name: /^Delete 2 \(/ }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText(/^Deleted 1: /)).toBeVisible();
  await expect(page.getByRole("alert").filter({ hasText: "game.pkg" })).toBeVisible();
  // The one that is gone leaves the list; the other stays.
  await expect(page.getByRole("region", { name: "Empty folders" })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Package files" })).toBeVisible();
});
