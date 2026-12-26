// Home in a real browser, against the made-up engine (fixtures/engine.ts): a PS4 whose helper is
// not running, low space, the games installed lately, the health card and the recent activity. No
// engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { FAILED_500, INTERNAL, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const GAMES = {
  body: {
    games: [
      { title_id: "CUSA07211", name: "Game One", version: "01.03", kind: "game", size: 30e9, location: "internal" },
      { title_id: "CUSA00002", name: "Game Two", version: "01.00", kind: "game", size: 10e9, location: "internal" },
    ],
  },
};

test("a helper that isn't running: Home says that, sends the helper, and says when it answers", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let sent = "";
  let up = false;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/status") return up ? undefined : { body: { ok: false } };
    if (path === "/api/payload/send") {
      sent = req.url();
      return { body: { ok: true, bytes: 200000 } };
    }
    return undefined;
  });
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Helper not running");
  const panel = page.getByTestId("home-console");
  await expect(panel.getByRole("heading", { name: "Helper not running" })).toBeVisible();
  // Tiles that need the helper say so.
  await expect(page.getByRole("region", { name: "Quick actions" }).getByText("Needs the helper").first()).toBeVisible();
  await panel.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByText("Helper sent. It can take a few seconds to start.")).toBeVisible();
  expect(sent).toContain("host=192.0.2.10");
  up = true;
  await expect(panel.getByText("The helper is running and answers.")).toBeVisible();
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
  expect(errors).toEqual([]);
});

test("a helper send that fails is said plainly", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return { body: { ok: false } };
    if (path === "/api/payload/send") return INTERNAL;
    return undefined;
  });
  await openScreen(page, "/home", "Home");
  await page.getByTestId("home-console").getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByTestId("home-console").getByRole("alert")).toContainText("Couldn't send the helper.");
  expect(errors).toEqual([]);
});

test("low space on the PS4 shows a card that leads to Cleanup", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/volumes"
      ? { body: { ok: true, volumes: [{ path: "/user", fs: "ufs", total: 862e9, free: 4e9, writable: true }] } }
      : undefined,
  );
  await openScreen(page, "/home", "Home");
  await expect(page.getByText("The PS4 is running out of space")).toBeVisible();
  await expect(page.getByTestId("home-health-problems")).toContainText("less than 10 GiB free");
  await page.getByRole("main").getByRole("link", { name: "Clean Up", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Clean Up", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the games installed lately are shown, and See all opens Games", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/games" ? GAMES : undefined));
  await openScreen(page, "/home", "Home");
  const recent = page.getByTestId("recent-games");
  await expect(recent.getByText("Game One")).toBeVisible();
  await expect(recent.getByText("Game Two")).toBeVisible();
  await expect(page.getByTestId("home-health-ok")).toHaveText("Everything looks fine.");
  await page.getByRole("main").getByRole("link", { name: "See all" }).first().click();
  await expect(page.getByRole("heading", { level: 1, name: "Games", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("no games yet, and no activity yet, are each said so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/home", "Home");
  await expect(page.getByText("No games or apps installed yet.")).toBeVisible();
  await expect(page.getByText("Nothing yet. Uploads, installs and sends show up here.")).toBeVisible();
  await expect(page.getByText("No notifications.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("recent activity filters to the failed jobs", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => {
    const now = Date.now();
    window.localStorage.setItem(
      "ps4upload.activity.v1",
      JSON.stringify([
        { id: "a", kind: "upload", label: "good.pkg", startedAt: now - 20_000, endedAt: now - 10_000, outcome: "done" },
        { id: "b", kind: "install", label: "bad.pkg", startedAt: now - 9_000, endedAt: now - 5_000, outcome: "failed" },
      ]),
    );
  });
  await mockEngine(page);
  await openScreen(page, "/home", "Home");
  const main = page.getByRole("main");
  await expect(main.getByTitle("good.pkg")).toBeVisible();
  await page.getByRole("group", { name: "Show activity" }).getByRole("button", { name: "Failed" }).click();
  await expect(main.getByTitle("bad.pkg")).toBeVisible();
  await expect(main.getByTitle("good.pkg")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a PS4 that doesn't answer: Home says so, and Look for it finds it at its new address", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await seedConsole(page);
  allow(/status of 502/);
  const at = "192.0.2.77";
  let on = false;
  let vpn: string | null = null;
  const asked = await mockEngine(page, (path, req) => {
    if (path === "/api/net/way") return { body: { vpn, same_network: true, own: "192.0.2.9" } };
    if (path === "/api/ps4/status" && !req.url().includes(at)) return { status: 502, body: { error: "no answer", reason: "unreachable" } };
    if (path === "/api/consoles/discover") return { body: { consoles: on ? [{ addr: at, name: "PS4-123", helper_running: true }] : [] } };
    return undefined;
  });
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-connection-badge")).toHaveText("No answer from this PS4");
  const panel = page.getByTestId("home-console");
  await panel.getByRole("button", { name: "Look for it" }).click();
  await expect(panel.getByTestId("console-look-result")).toContainText("It wasn't found.");
  vpn = "wg0";
  await panel.getByRole("button", { name: "Look for it" }).click();
  await expect(panel.getByTestId("console-look-result")).toContainText("A VPN is in the way (wg0)");
  on = true;
  await panel.getByRole("button", { name: "Look for it" }).click();
  await expect(panel.getByTestId("console-look-result")).toContainText(`answers at ${at}`);
  await panel.getByRole("button", { name: `Switch to ${at}` }).click();
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
  // Its name went along, and nothing was sent to it.
  expect(await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.consoles.v1") ?? "{}"))).toMatchObject({ consoles: [{ addr: at, name: "Living room" }], selected: at });
  expect(asked).not.toContain("/api/payload/send");
  expect(errors).toEqual([]);
});

test("on a phone, what a PS4 needs comes before what waits for it", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await seedConsole(page);
  let up = false;
  await mockEngine(page, (path) => (path === "/api/ps4/status" && !up ? { body: { ok: false } } : undefined));
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-console").getByRole("button", { name: "Send helper" })).toBeVisible();
  const top = async (l: ReturnType<typeof page.getByTestId>) => (await l.boundingBox())!.y;
  const actions = page.getByRole("region", { name: "Quick actions" });
  expect(await top(page.getByTestId("home-console"))).toBeLessThan(await top(actions));
  up = true;
  await page.getByRole("button", { name: "Check again" }).click();
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
  expect(await top(page.getByTestId("home-console"))).toBeGreaterThan(await top(actions));
});

test("a PS4 in rest mode needs a wake, not setting up", async ({ page }) => {
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/status"
      ? { status: 502, body: { error: "The PS4 is in rest mode.", reason: "helper_not_running", power: "standby" } }
      : undefined,
  );
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-connection-badge")).toHaveText("In rest mode");
  await expect(page.getByTestId("home-console").getByRole("button", { name: "Send helper" })).toHaveCount(0);
});

test("Home greets the user, and a game, a server and the bell are a press away", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => {
    if (path === "/api/ps4/games") return GAMES;
    if (path === "/api/sources") return { body: { sources: [{ id: "nas-1", name: "Home NAS", protocol: "smb", host: "192.0.2.20" }] } };
    return undefined;
  });
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-greeting")).toContainText(", Player");
  await expect(page.getByTestId("recent-games").getByRole("link", { name: /Game One/ })).toHaveAttribute("href", /games\/CUSA07211$/);
  await expect(page.getByRole("main").getByRole("link", { name: "View all" })).toHaveAttribute("href", /notifications$/);
  await page.getByTestId("home-servers").getByRole("button", { name: "Browse" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Shared Folders" })).toBeVisible();
  await expect.poll(() => asked.includes("/api/sources/browse")).toBe(true);
  expect(errors).toEqual([]);
});

for (const width of [1280, 390])
  test(`while something runs, Home starts with it: its game, one large number, and Stop goes with it (${width}px)`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await page.setViewportSize({ width, height: 844 });
    await seedConsole(page);
    let bytes = 42e8;
    let state = "running";
    await mockEngine(page, (path) => {
      if (path === "/api/ps4/games") return GAMES;
      if (path === "/api/ps4/saves") return { body: { titles: [{ user: "10c8cf6e", title_id: "CUSA07211", size: 2048, saves: [{ name: "SAVE0", size: 2048, complete: true }] }] } };
      if (path === "/api/ps4/saves/backups") return { body: { dir: "/b", backups: [{ title_id: "CUSA07211", folder: "/b/CUSA07211/20261208-093000", created: "20261208-093000", console: "192.0.2.10", users: ["10c8cf6e"], files: 2, bytes: 10 }] } };
      if (path === "/api/ps4/saves/restore") return { body: { title_id: "CUSA07211", safety_backup: "/kept", transfers: ["t1"], users: [], skipped: [] } };
      if (path === "/api/transfers") return { body: { transfers: [{ id: "t1", addr: "192.0.2.10", src: "/b", dest: "/d", state, bytes_done: bytes, bytes_total: 1e10 }] } };
      return undefined;
    });
    await page.route("**/api/collection/games/*/cover?*", (route) =>
      route.fulfill({ contentType: "image/svg+xml", body: '<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512"><rect width="512" height="512" fill="#8a3ffc"/><circle cx="256" cy="256" r="140" fill="#ffb000"/></svg>' }),
    );
    await openScreen(page, "/home", "Home");
    await expect(page.getByTestId("home-play")).toBeVisible();
    // Nothing runs: nothing is said about it.
    await expect(page.getByTestId("home-now")).toHaveCount(0);
    await page.evaluate(() => (window.location.hash = "#/saves"));
    await page.getByRole("button", { name: "Restore…" }).first().click();
    await page.getByRole("dialog").getByRole("button", { name: "Put back" }).click();
    await page.getByRole("dialog", { name: "Restore saves" }).getByRole("button", { name: "Restore", exact: true }).click();
    await page.evaluate(() => (window.location.hash = "#/home"));
    const now = page.getByTestId("home-now");
    await expect(now.getByRole("heading", { name: "Game One" })).toBeVisible();
    await expect(now.getByTestId("home-now-pct")).toHaveText("42%");
    await expect(now.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "42");
    // The first thing on Home, above Play.
    const top = async (id: string) => (await page.getByTestId(id).boundingBox())!.y;
    expect(await top("home-now")).toBeLessThan(await top("home-play"));
    bytes = 1e10;
    await expect(now.getByTestId("home-now-pct")).toHaveText("99%");
    state = "done";
    await expect(now).toHaveCount(0);
    // In the history with its picture.
    await expect(page.getByTestId("activity-art").first()).toBeVisible();
    expect(errors).toEqual([]);
  });
