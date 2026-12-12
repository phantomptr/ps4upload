// The app's frame in a real browser, against a made-up engine (fixtures/engine.ts): Help's deep
// links, the phone's More screen, Home's cards and Bug Report's draft. No console is contacted.
import { expect, test } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("a Help link opens its answer in its topic", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/faq?item=fan");
  await expect(page.getByRole("heading", { level: 1, name: "Help", exact: true })).toBeVisible();
  await expect(page.getByRole("tab", { name: /The PS4/ })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator('[data-faq-item="fan"] details')).toHaveAttribute("open", "");
  // A search looks in every topic.
  await page.getByPlaceholder("Search the questions").fill("SmartScreen");
  await expect(page.locator("[data-faq-item]")).toHaveCount(1);
  // A screen's Help link lands on its answer.
  await openScreen(page, "/activity", "Activity & Logs");
  await page.getByTestId("page-help").click();
  await expect(page.locator('[data-faq-item="logs"] details')).toHaveAttribute("open", "");
  expect(errors).toEqual([]);
});

test("on a phone, More lists every screen and finds one by name", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/home", "Home");
  await page.locator("[data-bottom-nav]").getByRole("link", { name: "More", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "More", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Files & Storage" })).toBeVisible();
  await page.getByPlaceholder("Search screens").fill("clean");
  await page.getByRole("link", { name: "Clean Up" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Clean Up", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Bug Report keeps what was written and says what goes in", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/bug-report", "Bug Report");
  await page.getByLabel("What happened?").fill("It froze on Install");
  await expect(page.getByTestId("bug-included")).toContainText("PS4 helper logs");
  await openScreen(page, "/home", "Home");
  await openScreen(page, "/bug-report", "Bug Report");
  await expect(page.getByLabel("What happened?")).toHaveValue("It froze on Install");
  // "When did it happen?": the report asks for the engine's log from then on.
  await page.getByTestId("bug-range").getByRole("button", { name: "Last 6 hours" }).click();
  const sent = page.waitForRequest((r) => r.url().includes("/api/bugreport") && r.method() === "POST");
  await page.getByRole("button", { name: "Create report" }).click();
  const body = (await sent).postDataJSON() as { since_ms?: number };
  expect(Date.now() - (body.since_ms ?? 0)).toBeGreaterThan(5.9 * 3600_000);
  expect(Date.now() - (body.since_ms ?? 0)).toBeLessThan(6.1 * 3600_000);
  expect(errors).toEqual([]);
});

test("the bell's See all opens Notifications, with its three tabs", async ({ page }) => {
  const errors = watchErrors(page);
  await mockEngine(page);
  await seedConsole(page);
  await page.goto("/#/home");
  await page.getByTestId("inbox-bell").locator("visible=true").first().click();
  await page.getByRole("dialog", { name: "Notifications" }).getByRole("link", { name: "See all" }).click();
  await expect(page).toHaveURL(/#\/notifications$/);
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { name: "Notifications", level: 1 })).toBeVisible();
  await main.getByRole("tab", { name: "Settings" }).click();
  await expect(page).toHaveURL(/tab=settings/);
  await main.getByRole("tab", { name: "On the PS4" }).click();
  await expect(page).toHaveURL(/tab=ps4/);
  expect(errors.errors).toEqual([]);
});

test("Activity › Stats sums up what ended and saves it as CSV", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => {
    const now = Date.now();
    window.localStorage.setItem(
      "ps4upload.activity.v1",
      JSON.stringify([
        { id: "a", kind: "upload", label: "game.pkg", startedAt: now - 20_000, endedAt: now - 10_000, outcome: "done", bytes: 50_000_000 },
        { id: "b", kind: "install", label: "game.pkg", startedAt: now - 9_000, endedAt: now - 5_000, outcome: "failed" },
      ]),
    );
  });
  await mockEngine(page);
  await page.goto("/#/activity?tab=tasks&view=stats");
  const stats = page.getByTestId("activity-stats");
  await expect(stats.getByText("Ended")).toBeVisible();
  await expect(stats.getByText("game.pkg")).toBeVisible();
  const file = page.waitForEvent("download");
  await stats.getByRole("button", { name: "Export CSV" }).click();
  expect((await file).suggestedFilename()).toBe("ps4upload-activity.csv");
  expect(errors).toEqual([]);
});

test("Audit log lists changes and filters by who asked", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const now = Date.now();
  await mockEngine(page, (path) =>
    path === "/api/audit"
      ? {
          body: {
            entries: [
              { at_ms: now, method: "POST", path: "/api/ps4/fs/delete", addr: "192.0.2.10", via: "mcp", status: 200, ms: 40 },
              { at_ms: now - 1000, method: "POST", path: "/api/queue", addr: "192.0.2.10", via: "app", status: 200, ms: 5 },
            ],
          },
        }
      : undefined,
  );
  await page.goto("/#/tasks");
  await page.getByRole("tab", { name: "Audit log" }).click();
  const log = page.getByTestId("audit-log");
  await expect(log.getByText("POST /api/ps4/fs/delete")).toBeVisible();
  await log.getByRole("button", { name: "AI assistant" }).click();
  await expect(log.getByText("POST /api/queue")).toBeHidden();
  await expect(log.getByText("POST /api/ps4/fs/delete")).toBeVisible();
  expect(errors).toEqual([]);
});

test("after an update, What's new opens once with the releases since the last version seen and closes with its button", async ({ page }) => {
  // The last version this browser saw was an old one: this start is an update.
  await page.addInitScript(() => {
    if (!sessionStorage.getItem("seeded")) {
      localStorage.setItem("ps4upload.whatsNewSeen.v1", JSON.stringify({ version: "0.0.1", since: 0, dismissed: true }));
      sessionStorage.setItem("seeded", "1");
    }
  });
  await mockEngine(page);
  await page.goto("/#/home");
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("heading", { level: 2 })).toContainText("What's new");
  await expect(dialog.getByRole("button", { name: "View on GitHub" })).toBeVisible();
  await dialog.getByTestId("dialog-close").click();
  await expect(dialog).toHaveCount(0);
  // Once: a reload shows nothing.
  await page.reload();
  await expect(page.getByTestId("whats-new-dialog")).toHaveCount(0);
});

test("on a phone, What's new keeps its close button below the status bar and it can be tapped", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 700 });
  // An Android status bar of 40 px, as the phone app sets it; the long changelog of several releases.
  await page.addInitScript(() => {
    if (!sessionStorage.getItem("seeded")) {
      localStorage.setItem("ps4upload.whatsNewSeen.v1", JSON.stringify({ version: "0.0.1", since: 0, dismissed: true }));
      sessionStorage.setItem("seeded", "1");
    }
  });
  await mockEngine(page);
  await page.goto("/#/home");
  await page.addStyleTag({ content: ":root { --sys-inset-top: 40px !important; }" });
  const close = page.getByRole("dialog").getByTestId("dialog-close");
  await expect(close).toBeVisible();
  const box = (await close.boundingBox())!;
  expect(box.y).toBeGreaterThanOrEqual(40);
  await close.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("Help is one screen: the old About and What's new addresses open its tabs", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/about", "Help");
  await expect(page.getByRole("tab", { name: "About", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByTestId("about-hero")).toBeVisible();
  await page.goto("/#/changelog");
  await expect(page.getByRole("tab", { name: "What's new", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(page).toHaveURL(/#\/faq\?tab=whats-new$/);
  expect(errors).toEqual([]);
});

test("Volumes lists the PS4's drives and ejects a USB drive after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) =>
    path === "/api/ps4/volumes"
      ? {
          body: {
            ok: true,
            volumes: [
              { path: "/user", fs: "ufs", total: 862e9, free: 412e9, writable: true },
              { path: "/mnt/usb0", fs: "exfatfs", total: 64e9, free: 30e9, writable: true },
            ],
          },
        }
      : undefined,
  );
  await openScreen(page, "/volumes", "Volumes");
  const details = page.getByTestId("volumes-details");
  await expect(details.getByText("/mnt/usb0")).toBeVisible();
  await expect(details.getByText("exfatfs")).toBeVisible();
  await page.getByRole("button", { name: /^Eject / }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Eject", exact: true }).click();
  await expect(page.getByText("can be pulled out now.", { exact: false })).toBeVisible();
  expect(asked).toContain("/api/ps4/usb/eject");
  expect(errors).toEqual([]);
});

test("a saved PS4 that answers at a new address is offered, and Switch moves it there", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/Failed to load resource: the server responded with a status of 504/);
  await seedConsole(page);
  // Found once before at its old address, with its ID.
  await page.addInitScript((addr) => {
    window.localStorage.setItem("ps4upload.console_ids.v1", JSON.stringify({ [addr]: "A1B2C3D4E5F6" }));
  }, TEST_PS4.addr);
  let moved = false;
  await mockEngine(page, (path, req) => {
    const at = new URL(req.url()).searchParams.get("addr");
    if (path === "/api/ps4/status" && at === TEST_PS4.addr && !moved)
      return { status: 504, body: { error: "no answer", reason: "unreachable" } };
    if (path === "/api/consoles/discover")
      return { body: { consoles: [{ addr: "192.0.2.77", name: "PS4", host_id: "A1B2C3D4E5F6", status: "on" }] } };
    return undefined;
  });
  await openScreen(page, "/home", "Home");
  const banner = page.getByTestId("moved-console");
  await expect(banner).toContainText("Your PS4 now answers at 192.0.2.77.", { timeout: 30_000 });
  moved = true;
  await banner.getByRole("button", { name: "Switch to 192.0.2.77" }).click();
  await expect(banner).toHaveCount(0);
  const saved = await page.evaluate(() => window.localStorage.getItem("ps4upload.consoles.v1"));
  expect(JSON.parse(saved ?? "{}")).toMatchObject({
    consoles: [{ addr: "192.0.2.77", name: TEST_PS4.name }],
    selected: "192.0.2.77",
  });
  expect(errors).toEqual([]);
});

test("every screen's old address opens what holds it now", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  const moved: [string, RegExp, string][] = [
    ["/install", /#\/send$/, "Upload & Install"],
    ["/upload", /#\/send$/, "Upload & Install"],
    ["/sources", /#\/shared-folders$/, "Shared Folders"],
    ["/hardware", /#\/console$/, "Hardware"],
    ["/users#remote-play", /#\/accounts#remote-play$/, "Accounts"],
    ["/search", /#\/files\?view=search$/, "Files"],
    ["/disk-usage", /#\/files\?view=space$/, "Files"],
    ["/processes", /#\/payloads\?tab=ps4&open=processes$/, "Payloads"],
    ["/activity", /#\/tasks\?view=history$/, "Activity & Logs"],
    ["/transfers", /#\/tasks\?view=now$/, "Activity & Logs"],
    ["/logs", /#\/tasks\?tab=logs$/, "Activity & Logs"],
  ];
  for (const [old, now, title] of moved) {
    await page.goto(`/#${old}`);
    await expect(page, old).toHaveURL(now);
    await expect(page.getByRole("heading", { level: 1, name: title, exact: true }), old).toBeVisible();
  }
  expect(errors).toEqual([]);
});

test("every screen can be pinned, each with a live button", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/home", "Home");
  const nav = page.getByTestId("desktop-sidebar");
  const pins = nav.getByRole("button", { name: /^Pin / });
  const all = await pins.count();
  expect(all).toBeGreaterThan(12);
  for (let left = all; left > 0; left--) {
    await expect(pins.first()).toBeEnabled();
    await pins.first().focus();
    await page.keyboard.press("Enter");
    await expect(pins).toHaveCount(left - 1);
  }
  await expect(nav.getByTestId("nav-pinned").getByRole("link")).toHaveCount(all);
  expect(errors).toEqual([]);
});
