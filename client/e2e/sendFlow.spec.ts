// From choosing a package to playing it, against the made-up engine (fixtures/engine.ts): the way
// for a PS4 that can't reach this computer, a list that waits for the helper, an update that waits
// for its game, what comes after an install, and a drive with no room. No engine runs and no PS4 is
// contacted.
import { expect, test, type Page, type Request } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

const item = (p: Record<string, unknown>) => ({ console: TEST_PS4.addr, addr: TEST_PS4.addr, kind: "install", runs: 1, added_at_ms: 1, ...p });
const NOT_RUNNING: Answer = { status: 502, body: { error: "nothing answers on port 9130", reason: "helper_not_running" } };

/** A package picked by its path, and the queue it goes on. */
async function pick(page: Page, path: string): Promise<void> {
  const field = page.getByPlaceholder("Full path of a file or folder");
  // (Folded away until it is asked for.)
  if (!(await field.isVisible())) await page.getByText("Or type a path on the engine's computer").click();
  await field.fill(path);
  await page.getByTestId("install-drop-zone").getByRole("button", { name: "Add to the list" }).click();
}

const GOOD = (path: string) => ({ ok: true, free: 1e12, need: 1, items: [{ path, ok: true, checks: [], package: { path, file: "Game.pkg", kind: "game", title: "Game One", title_id: "CUSA00001", size: 1 } }] });

/** Answers the queue: what is posted is kept. */
function queue(added: Record<string, unknown>[], path: string, req: Request): Answer | undefined {
  if (path !== "/api/queue" || req.method() !== "POST") return undefined;
  added.push(bodyOf(req));
  return { body: item({ id: `q${added.length}`, status: "queued", label: "x", request: {} }) };
}

test("a package that passes its checks goes on the list with no question", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const added: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/install/preflight") return { body: GOOD("/pc/Game.pkg") };
    if (path === "/api/ps4/install/reach") return { body: { ok: true, console: "ok" } };
    return queue(added, path, req);
  });
  await openScreen(page, "/send", "Upload & Install");
  await pick(page, "/pc/Game.pkg");
  await expect.poll(() => added.length).toBe(1);
  expect(added[0]).toMatchObject({ kind: "install", request: { src: "/pc/Game.pkg" } });
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a PS4 that can't reach this computer: said before anything is on the list, and one press goes the other way", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const added: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/install/preflight") return { body: GOOD("/pc/Game.pkg") };
    if (path === "/api/ps4/install/reach") return { body: { ok: false, console: "failed", error: "no answer" } };
    if (path === "/api/ps4/fs/list") return { body: { path: "/data/pkg", entries: [{ name: "Other.pkg", kind: "file", size: 1, mtime: 0 }], more: false } };
    return queue(added, path, req);
  });
  await openScreen(page, "/send", "Upload & Install");
  await pick(page, "/pc/Game.pkg");
  const dialog = page.getByRole("dialog", { name: "Before installing" });
  await expect(dialog).toContainText("Allow PS4Upload through this computer's firewall (port 19311)");
  expect(added).toEqual([]);
  await dialog.getByRole("button", { name: "Copy to the PS4 first, then install" }).click();
  await expect.poll(() => added.length).toBe(2);
  expect(added[0]).toMatchObject({ kind: "upload", request: { src: "/pc/Game.pkg", dest: "/data/pkg" } });
  expect(added[1]).toMatchObject({ kind: "install", request: { path: "/data/pkg/Game.pkg" } });
  expect(errors).toEqual([]);
});

test("the copy never goes over a file of the same name", async ({ page }) => {
  await seedConsole(page);
  const added: Record<string, unknown>[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/queue" && req.method() === "GET")
      return { body: { items: [item({ id: "f1", label: "Game.pkg", status: "failed", code: "console_cannot_reach", error: "no answer", request: { src: "/pc/Game.pkg" } })], consoles: [] } };
    if (path === "/api/ps4/fs/list") return { body: { path: "/data/pkg", entries: [{ name: "Game.pkg", kind: "file", size: 1, mtime: 0 }], more: false } };
    return queue(added, path, req);
  });
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByRole("alert").filter({ hasText: "The PS4 can't reach this computer" })).toBeVisible();
  await page.getByTestId("install-fixes").getByRole("button", { name: "Copy to the PS4 first, then install" }).click();
  await expect.poll(() => added.length).toBe(2);
  const dest = (added[0].request as { dest: string }).dest;
  expect(dest).toMatch(/^\/data\/pkg\/\d+$/);
  expect(added[1]).toMatchObject({ request: { path: `${dest}/Game.pkg` } });
});

test("a list that waits for the helper says so, and sends it from there", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  let up = false;
  let sends = 0;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/status") return up ? undefined : NOT_RUNNING;
    if (path === "/api/payload/send") {
      up = true;
      sends += 1;
      return { body: { ok: true, bytes: 1, helper: true } };
    }
    if (path === "/api/queue" && req.method() === "GET")
      return {
        body: {
          items: [item({ id: "q1", label: "Game.pkg", status: "queued", position: 0, request: { src: "/pc/Game.pkg" } })],
          consoles: [{ console: TEST_PS4.addr, state: "waiting", queued: 1, waiting_for: up ? null : "console" }],
        },
      };
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  const waits = page.getByTestId("queue-waits");
  await expect(waits).toContainText("Waiting for the PS4's helper to answer");
  expect(sends).toBe(0);
  await waits.getByRole("button", { name: "Send helper" }).click();
  await expect(waits).toHaveCount(0, { timeout: 15000 });
  expect(sends).toBe(1);
  expect(errors).toEqual([]);
});

test("an update whose game did not install waits, and can be installed anyway", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: string[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posted.push(path);
    if (path === "/api/queue")
      return {
        body: {
          items: [
            item({ id: "g", label: "Game.pkg", status: "failed", code: "refused", ps4_code: "0x80990039", request: { src: "/pc/Game.pkg" } }),
            item({ id: "u", label: "Update.pkg", status: "paused", code: "game_not_installed", error: "The game this belongs to did not install.", position: 0, request: { src: "/pc/Update.pkg" } }),
          ],
          consoles: [],
        },
      };
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  const row = page.getByRole("listitem").filter({ hasText: "Update.pkg" });
  await expect(row).toContainText("Waiting for its game");
  await expect(row).toContainText("It goes on by itself once the game is installed from this list.");
  // Start queue is for what somebody paused.
  await expect(page.getByTestId("queue-controls").getByRole("button", { name: "Start queue" })).toHaveCount(0);
  await row.getByRole("button", { name: "Install anyway" }).click();
  await expect.poll(() => posted).toContain("/api/queue/u/resume");
  expect(errors).toEqual([]);
});

test("after an install: the game's page, Launch where it is on, and the copy deleted after asking", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 404/);
  await seedConsole(page);
  const deleted: unknown[] = [];
  const launched: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/queue")
      return {
        body: {
          items: [item({ id: "q1", label: "Game.pkg", status: "done", title_id: "CUSA00001", request: { path: "/data/pkg/Game.pkg" }, info: { type: "PS4GD", size: 2 * 1024 ** 3 } })],
          consoles: [],
        },
      };
    if (path === "/api/settings/experimental") return { body: { launch_games: true, delete_users: false } };
    if (path === "/api/ps4/apps/launch") {
      launched.push(bodyOf(req));
      return { body: { ok: true } };
    }
    if (path === "/api/ps4/apps/running") return { body: launched.length ? { ok: true, running: true, title_id: "CUSA00001" } : { ok: true, running: false } };
    if (path === "/api/ps4/fs/delete") {
      deleted.push(bodyOf(req));
      return { body: { job: "j1" } };
    }
    // The delete is over and off the PS4's list: the file is gone.
    if (path === "/api/ps4/jobs") return { body: { jobs: [] } };
    if (path === "/api/ps4/fs/stat" && deleted.length) return { status: 404, body: { error: "not there", reason: "not_found" } };
    return undefined;
  });
  await openScreen(page, "/send", "Upload & Install");
  const next = page.getByTestId("install-next");
  await expect(next.getByRole("link", { name: "Open the game's page" })).toHaveAttribute("href", /games\/CUSA00001$/);
  expect(launched).toEqual([]);
  await next.getByRole("button", { name: "Launch" }).click();
  await expect.poll(() => launched.length).toBe(1);
  const copy = page.getByTestId("kept-copy");
  await expect(copy).toContainText("The package is still on the PS4 too (2.00 GiB).");
  await copy.getByRole("button", { name: "Delete the package" }).click();
  expect(deleted).toEqual([]);
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete" }).click();
  await expect(copy).toHaveCount(0);
  expect(deleted).toEqual([{ addr: TEST_PS4.addr, path: "/data/pkg/Game.pkg" }]);
  expect(errors).toEqual([]);
});

test("an upload with no room leads to making room, and the next one starts in the same folder", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const t = { id: "t1", job_id: "j1", addr: TEST_PS4.addr, src: "/pc/big.bin", dest: "/data", state: "failed", reason: "no_room", error: "no room", bytes_done: 0, bytes_total: 5 * 1024 ** 3, files_done: 0, files_total: 1, speed_bps: 0 };
  await mockEngine(page, (path, req) => (path === "/api/transfers" ? (req.method() === "POST" ? { body: { id: "t2" } } : { body: { transfers: [t] } }) : undefined));
  await openScreen(page, "/send", "Upload & Install");
  await expect(page.getByTestId("transfer-make-room")).toHaveAttribute("href", /cleanup\?plan=1&need=5368709120$/);
  await pick(page, "/pc/readme.txt");
  await expect(page.getByTestId("send-dest-room")).toContainText("free of");
  await page.getByTestId("send-dest").fill("/data/notes");
  await page.getByRole("dialog").getByRole("button", { name: "Upload here" }).click();
  await expect(page.getByText("Uploads added: 1.")).toBeVisible();
  await pick(page, "/pc/other.txt");
  await expect(page.getByTestId("send-dest")).toHaveValue("/data/notes");
  expect(errors).toEqual([]);
});

test("Upload & Install has one main button", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/send", "Upload & Install");
  const primary = await page
    .getByRole("main")
    .locator("a, button")
    .filter({ visible: true })
    .evaluateAll((els) => els.filter((e) => e.className.includes("var(--accent-fill)")).map((e) => e.textContent?.trim()));
  expect(primary).toHaveLength(1);
});
