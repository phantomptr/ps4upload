// Several devices on one PS4, against the made-up engine: a fresh app finds a PS4 whose helper
// another device sent and is in with one press; a helper that has not let this device in; sending
// the helper over a running one; the devices list. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, VERSION, bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

const FOUND: Answer = { body: { consoles: [{ addr: TEST_PS4.addr, name: "PS4-123", helper_running: true }] } };
const SEND = "/api/payload/send";
const statusOf = (body: object): Answer => ({ body });
const waits = (why: string) => statusOf({ ok: false, helper_running: true, paired: false, why });
const ready = (version = VERSION) => statusOf({ ok: true, firmware: "9.00", version, paired: true });

test.describe("a fresh app on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("finds the PS4 whose helper runs by itself, and one Add connects it", async ({ page }) => {
    const { errors } = watchErrors(page);
    const asked = await mockEngine(page, (path) => (path === "/api/consoles/discover" ? FOUND : undefined));
    await page.goto("/");
    const row = page.getByTestId("found-consoles").getByRole("listitem");
    await expect(row).toContainText("PS4-123");
    await expect(row).toContainText("PS4Upload is already running");
    await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
    // The only one: ready for one press.
    await expect(row.getByRole("button", { name: "Add" })).toBeFocused();
    await row.getByRole("button", { name: "Add" }).click();
    await expect(page.getByTestId("firstrun-ready")).toContainText("Your PS4 is ready.");
    await expect(page.getByTestId("loader-host")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);

    await page.getByRole("link", { name: "Go to Home" }).click();
    await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
    await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
    expect(asked).not.toContain(SEND);
    expect(errors).toEqual([]);
  });

  test("several found: nothing is picked out, each has its own Add", async ({ page }) => {
    await mockEngine(page, (path) =>
      path === "/api/consoles/discover"
        ? { body: { consoles: [{ addr: "192.0.2.11", helper_running: true }, { addr: TEST_PS4.addr, helper_running: true }] } }
        : undefined,
    );
    await page.goto("/");
    await expect(page.getByTestId("found-consoles").getByRole("button", { name: "Add" })).toHaveCount(2);
    await expect(page.getByTestId("found-consoles").locator(":focus")).toHaveCount(0);
  });

  test("a helper that went away meanwhile goes on with the setup steps", async ({ page }) => {
    await mockEngine(page, (path) => {
      if (path === "/api/consoles/discover") return FOUND;
      if (path === "/api/ps4/status") return statusOf({ ok: false });
      return undefined;
    });
    await page.goto("/");
    await page.getByTestId("found-consoles").getByRole("button", { name: "Add" }).click();
    await expect(page.getByTestId("loader-host")).toBeVisible();
    await expect(page.getByRole("button", { name: "Send helper" })).toBeEnabled();
  });

  test("waiting for another device's Allow gets in by itself", async ({ page }) => {
    const { errors } = watchErrors(page);
    let status = waits("approval");
    const asked = await mockEngine(page, (path) => {
      if (path === "/api/consoles/discover") return FOUND;
      if (path === "/api/ps4/status") return status;
      return undefined;
    });
    await page.goto("/");
    await page.getByTestId("found-consoles").getByRole("button", { name: "Add" }).click();
    const dialog = page.getByRole("dialog", { name: "Pair with this PS4" });
    await expect(dialog).toContainText("Waiting for someone to allow this device");
    await expect(dialog).toContainText("press Allow");
    await expect(page.getByRole("button", { name: /helper/i })).toHaveCount(0);
    status = ready();
    await expect(dialog).toHaveCount(0, { timeout: 15_000 });
    await expect(page.getByTestId("firstrun-ready")).toContainText("Your PS4 is ready.");
    expect(asked).not.toContain(SEND);
    expect(errors).toEqual([]);
  });
});

async function openWaiting(page: Page, why: string): Promise<ReturnType<Page["getByRole"]>> {
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? waits(why) : undefined));
  await openScreen(page, "/home", "Home");
  const dialog = page.getByRole("dialog", { name: "Pair with this PS4" });
  await expect(dialog).toBeVisible();
  return dialog;
}

test("a helper that lets no new device in: explained, and sent only when pressed", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let status = waits("closed");
  const asked = await mockEngine(page, (path) => {
    if (path === SEND) status = ready();
    return path === "/api/ps4/status" ? status : undefined;
  });
  await openScreen(page, "/home", "Home");
  const dialog = page.getByRole("dialog", { name: "Pair with this PS4" });
  await expect(dialog).toContainText("This helper lets no new device in");
  await expect(dialog).toContainText("version 0.0.8 or older");
  await expect(dialog).toContainText("what the other device is doing on the PS4 stops");
  // Closed, it stays closed; the PS4 is not called off, and no send is offered on the screen.
  await dialog.getByRole("button", { name: "Close" }).last().click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByTestId("home-console").getByRole("button", { name: "Send helper" })).toHaveCount(0);
  await expect(page.getByTestId("home-console")).toContainText("This PS4 has not accepted this app yet.");
  expect(asked).not.toContain(SEND);
  await page.getByTestId("pair-open").click();
  await dialog.getByTestId("pair-send-helper").click();
  await expect(dialog).toHaveCount(0, { timeout: 15_000 });
  expect(asked.filter((p) => p === SEND)).toHaveLength(1);
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
  expect(errors).toEqual([]);
});

test("an older engine's refusal is the pairing state too, not a PS4 that is off", async ({ page }) => {
  watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/status"
      ? { status: 403, body: { error: "This PS4 has not accepted this computer yet.", reason: "not_paired" } }
      : undefined,
  );
  await openScreen(page, "/connection", "Connection");
  await expect(page.getByRole("dialog", { name: "Pair with this PS4" })).toContainText("This helper lets no new device in");
  await page.getByTestId("dialog-close").click();
  await expect(page.getByTestId("needs-pairing")).toBeVisible();
  await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
});

test("a blocked device is told so", async ({ page }) => {
  const dialog = await openWaiting(page, "blocked");
  await expect(dialog).toContainText("This device is blocked on this PS4");
  await expect(dialog.getByTestId("pair-send-helper")).toHaveCount(0);
});

test("the code on the TV lets it in; a wrong one says so", async ({ page }) => {
  const { allow } = watchErrors(page);
  allow(/status of 403/);
  await seedConsole(page);
  let status = waits("code");
  const codes: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/pair") {
      codes.push(bodyOf(req).code);
      if (codes.length === 1) return { status: 403, body: { error: "That is not the code on the TV.", reason: "not_paired" } };
      status = ready();
      return { body: { ok: true } };
    }
    return path === "/api/ps4/status" ? status : undefined;
  });
  await openScreen(page, "/home", "Home");
  const dialog = page.getByRole("dialog", { name: "Pair with this PS4" });
  const field = dialog.getByLabel("Code on the TV");
  await field.fill("123");
  await field.press("Enter");
  await expect(dialog.getByRole("alert")).toHaveText("Type the code shown on the TV.");
  await field.fill("111111");
  await field.press("Enter");
  await expect(dialog.getByRole("alert")).toBeVisible();
  await expect(field).toHaveValue("");
  await field.fill("012345");
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  expect(codes).toEqual(["111111", "012345"]);
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
});

async function paletteSend(page: Page): Promise<void> {
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByRole("combobox", { name: /^Search, or just say it/ }).fill("Send the helper");
  // Enter goes to the card's button, and presses it.
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
}

test("sending the helper where the same one runs sends nothing", async ({ page }) => {
  await seedConsole(page);
  const asked = await mockEngine(page);
  await openScreen(page, "/home", "Home");
  await paletteSend(page);
  await expect(page.getByRole("alertdialog", { name: "The helper is already running" })).toContainText(`helper ${VERSION}`);
  expect(asked).not.toContain(SEND);
});

test("sending it over a newer one warns first", async ({ page }) => {
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => (path === "/api/ps4/status" ? ready("99.0.0") : undefined));
  await openScreen(page, "/home", "Home");
  await paletteSend(page);
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("Another device sent a newer helper.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toHaveCount(0);
  expect(asked).not.toContain(SEND);
});

const MESH = {
  supported: true,
  rev: 3,
  ev: 1,
  now: Date.now(),
  you: "me",
  settings: { require_approval: true, prune_days: 0 },
  devices: [
    { id: "me", name: "Pixel", kind: "android", os: "Android", app: VERSION, first: Date.now() - 9e4, last: Date.now(), ip: "192.0.2.50", online: true, activity: [] },
    { id: "mac", name: "MacBook", kind: "desktop", os: "macOS", app: VERSION, first: Date.now() - 9e8, last: Date.now(), ip: "192.0.2.51", online: true, activity: [{ kind: "upload", title: "Game.pkg", pct: 42 }] },
    { id: "old", name: "Old phone", kind: "android", first: Date.now() - 9e9, last: Date.now() - 9e8, online: false, activity: [] },
  ],
  events: [],
};

test("updating the helper while another device uploads asks, naming it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const asked = await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return ready("0.0.1");
    if (path === "/api/mesh/state") return { body: MESH };
    return undefined;
  });
  await openScreen(page, "/home", "Home");
  await page.getByTestId("home-console").getByRole("button", { name: "Update the helper" }).click();
  const ask = page.getByRole("alertdialog", { name: "Other devices are using this console" });
  await expect(ask).toContainText("MacBook: Upload Game.pkg 42%");
  await ask.getByRole("button", { name: "Cancel" }).click();
  expect(asked).not.toContain(SEND);
  await page.getByTestId("home-console").getByRole("button", { name: "Update the helper" }).click();
  await ask.getByRole("button", { name: "Send anyway" }).click();
  await expect.poll(() => asked.includes(SEND)).toBe(true);
  expect(asked.indexOf("/api/mesh/announce")).toBeLessThan(asked.indexOf(SEND));
  expect(errors).toEqual([]);
});

test.describe("the devices of a PS4", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("are Connection › Devices: connected now, first seen, block, remove, ask first", async ({ page }) => {
    const { errors } = watchErrors(page);
    await seedConsole(page);
    const changes: unknown[] = [];
    await mockEngine(page, (path, req) => {
      if (path === "/api/mesh/state") return { body: MESH };
      if (path === "/api/mesh/device" || path === "/api/mesh/settings") {
        changes.push(bodyOf(req));
        return { body: { supported: true } };
      }
      return undefined;
    });
    await openScreen(page, "/connection?tab=devices", "Devices");
    const card = page.getByTestId("devices");
    const rows = card.getByTestId("device");
    await expect(rows).toHaveCount(3);
    await expect(rows.nth(0)).toContainText("This device");
    await expect(rows.nth(1)).toContainText("Upload Game.pkg 42%");
    await expect(rows.nth(1)).toContainText("First seen:");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await rows.nth(2).getByRole("button", { name: "Remove" }).click();
    await page.getByTestId("confirm-ok").click();
    await expect.poll(() => changes.length).toBe(1);
    await rows.nth(1).getByRole("button", { name: "Block" }).click();
    await page.getByTestId("confirm-ok").click();
    await expect.poll(() => changes.length).toBe(2);
    await card.getByTestId("devices-ask-first").click();
    await expect.poll(() => changes.length).toBe(3);
    expect(changes).toEqual([
      { addr: TEST_PS4.addr, op: "remove", id: "old" },
      { addr: TEST_PS4.addr, op: "block", id: "mac" },
      { addr: TEST_PS4.addr, require_approval: false },
    ]);
    expect(errors).toEqual([]);
  });

  test("a new device asks over any screen: Allow", async ({ page }) => {
    await seedConsole(page);
    let asks: unknown[] = [{ id: "new", name: "Tablet", ip: "192.0.2.60", at: 1 }];
    await mockEngine(page, (path, req) => {
      if (path === "/api/mesh/state") return { body: { ...MESH, asks } };
      if (path === "/api/mesh/device") {
        expect(bodyOf(req)).toEqual({ addr: TEST_PS4.addr, op: "allow", id: "new" });
        asks = [];
        return { body: { supported: true } };
      }
      return undefined;
    });
    await openScreen(page, "/home", "Home");
    const ask = page.getByTestId("console-ask");
    await expect(ask).toContainText(`Tablet wants to use ${TEST_PS4.name}`);
    await ask.getByRole("button", { name: "Allow" }).click();
    await expect(ask).toHaveCount(0);
  });

  test("an older engine without devices says the helper is too old for the list", async ({ page }) => {
    const { errors, allow } = watchErrors(page);
    allow(/status of 404/);
    await seedConsole(page);
    await mockEngine(page, (path) => (path.startsWith("/api/mesh/") ? { status: 404, body: { error: "no" } } : undefined));
    await openScreen(page, "/connection?tab=devices", "Devices");
    await expect(page.getByText("Update the helper to see devices")).toBeVisible();
    await expect(page.getByTestId("devices")).toHaveCount(0);
    expect(errors).toEqual([]);
  });
});

test("one missed answer does not call the PS4 off", async ({ page }) => {
  const { allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  let misses = 0;
  await mockEngine(page, (path) => {
    if (path !== "/api/ps4/status") return undefined;
    if (misses > 0) {
      misses -= 1;
      return { status: 502, body: { error: "no answer", reason: "unreachable" } };
    }
    return ready();
  });
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
  misses = 1;
  await expect.poll(() => misses, { timeout: 20_000 }).toBe(0);
  await expect(page.getByTestId("home-connection-badge")).toHaveText("Connected");
  await expect(page.getByTestId("home-console").getByRole("button", { name: "Send helper" })).toHaveCount(0);
});

test("the Android app blocked from the network says so, until it is allowed", async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    w.PS4UploadNet = { granted: () => w.allowed === true, request: () => (w.allowed = true) };
  });
  await mockEngine(page);
  await openScreen(page, "/first-run", "Set up a PS4");
  const banner = page.getByTestId("android-local-network");
  await expect(banner).toContainText("Allow PS4Upload on your local network");
  await banner.getByRole("button", { name: "Allow" }).click();
  await expect(banner).toHaveCount(0);
});

test("TV mode does not look for PS4s by itself", async ({ page }) => {
  await page.addInitScript(() => window.localStorage.setItem("ps4upload.tv_mode.v1", "on"));
  const asked = await mockEngine(page);
  await openScreen(page, "/first-run", "Set up a PS4");
  await expect(page.getByRole("button", { name: "Find PS4s" })).toBeEnabled();
  await page.waitForTimeout(500);
  expect(asked).not.toContain("/api/consoles/discover");
});
