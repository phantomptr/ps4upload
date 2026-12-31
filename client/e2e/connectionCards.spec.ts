// Connection › Consoles, against the made-up engine: a card for each PS4 with the ways to reach it,
// each with its state and one button. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const OTHER = { addr: "192.0.2.11", name: "Bedroom" };
const NOT_RUNNING = { status: 502, body: { error: "nothing answers on port 9130", reason: "helper_not_running" } };

const seedTwo = (page: Page) =>
  page.addInitScript(
    (s) => {
      if (!localStorage.getItem("ps4upload.consoles.v1")) localStorage.setItem("ps4upload.consoles.v1", s);
    },
    JSON.stringify({ consoles: [TEST_PS4, OTHER], selected: TEST_PS4.addr }),
  );

test("a PS4's card says how it is reached, and nothing is sent to it before a press", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posts: string[] = [];
  page.on("request", (r) => {
    const path = new URL(r.url()).pathname;
    if (r.method() === "POST" && /payload|wake|bring|tailnet|nexhen|standby/.test(path)) posts.push(path);
  });
  await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");
  const card = page.getByTestId("console-card");
  await expect(card.getByTestId("console-chips")).toContainText("Firmware 9.00");
  await expect(card.getByTestId("console-chips")).toContainText("Internal storage");
  const ways = card.getByRole("region", { name: "Ways to reach it" });
  await expect(ways.getByRole("listitem")).toHaveCount(4);
  await expect(ways.getByTestId("consoles-reach-home")).toContainText("In use");
  await expect(ways.getByTestId("consoles-reach-tailscale")).toContainText("Not set up");
  await expect(ways.getByTestId("consoles-wake-row")).toContainText("Not set up");
  await expect(ways.getByTestId("consoles-restart-row")).toContainText("You send the helper");
  // One button a line.
  for (const row of await ways.getByRole("listitem").all()) await expect(row.getByRole("button")).toHaveCount(1);
  expect(posts).toEqual([]);
  // Waking goes through the Remote Play pairing, which Play sets up.
  await page.getByTestId("consoles-wake-setup").click();
  await expect(page).toHaveURL(/#\/play\/setup$/);
  expect(errors).toEqual([]);
});

test("Edit moves a PS4 to its new address with its name; a wrong or taken one is refused", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedTwo(page);
  await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");
  const home = page.getByRole("article", { name: TEST_PS4.name }).getByTestId("consoles-reach-home");
  await home.getByTestId("consoles-home-edit").click();
  const field = home.getByTestId("consoles-home-input");
  await expect(field).toHaveValue(TEST_PS4.addr);
  await field.fill("192.0.2");
  await field.press("Enter");
  await expect(home.getByRole("alert")).toContainText("doesn't look like an IP address");
  await field.fill(OTHER.addr);
  await field.press("Enter");
  await expect(home.getByRole("alert")).toHaveText("That address is on your list already.");
  await field.fill("192.0.2.77");
  await field.press("Enter");
  await expect(home).toContainText("192.0.2.77");
  await expect(home.getByTestId("consoles-home-edit")).toBeVisible();
  const saved = await page.evaluate(() => JSON.parse(localStorage.getItem("ps4upload.consoles.v1") ?? "{}"));
  expect(saved).toEqual({ consoles: [{ addr: "192.0.2.77", name: TEST_PS4.name }, OTHER], selected: "192.0.2.77" });
  expect(errors).toEqual([]);
});

test("another PS4's card is folded: it opens without being picked, and Use this one picks it", async ({ page }) => {
  await seedTwo(page);
  await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");
  const other = page.getByRole("article", { name: OTHER.name });
  await expect(other.getByTestId("console-card-status")).toHaveText(`Online · Home network ${OTHER.addr}`);
  await expect(other.getByTestId("consoles-reach-home")).toHaveCount(0);
  await other.getByTestId("console-card-open").click();
  await expect(other.getByTestId("consoles-reach-home")).toBeVisible();
  const selected = () => page.evaluate(() => JSON.parse(localStorage.getItem("ps4upload.consoles.v1") ?? "{}").selected);
  expect(await selected()).toBe(TEST_PS4.addr);
  await other.getByRole("button", { name: "Use this one" }).click();
  await expect.poll(selected).toBe(OTHER.addr);
  await expect(page.getByRole("article", { name: TEST_PS4.name }).getByTestId("console-card-open")).toBeVisible();
});

test("a device that asks to use the PS4 is answered on its card", async ({ page }) => {
  await seedConsole(page);
  let asks = [{ id: "d2", name: "Pixel", ip: "192.0.2.50", at: 1 }];
  const answers: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path === "/api/mesh/state")
      return { body: { ok: true, supported: true, rev: 1 + answers.length, ev: 0, now: 1, you: "d1", require_approval: true, devices: [{ id: "d1", name: "Mac", kind: "desktop", last: 1, online: true }], asks, events: [] } };
    if (path === "/api/mesh/device") {
      answers.push(bodyOf(req).op);
      asks = [];
      return { body: { ok: true } };
    }
    return undefined;
  });
  await openScreen(page, "/connection", "Consoles");
  const ask = page.getByTestId("console-card-ask");
  await expect(ask).toContainText("Pixel wants to use Living room");
  await ask.getByRole("button", { name: "Allow" }).click();
  await expect(ask).toHaveCount(0);
  expect(answers).toEqual(["allow"]);
  await page.getByTestId("consoles-devices-open").click();
  await expect(page.getByRole("heading", { level: 1, name: "Devices" })).toBeVisible();
});

for (const paired of [true, false])
  test(`a PS4 in rest mode ${paired ? "has Wake & sign in as the one main button" : "that is not paired says how to wake it"}`, async ({ page }) => {
    await seedConsole(page);
    await mockEngine(page, (path) => {
      if (path === "/api/ps4/status") return { status: 502, body: { error: "it is in rest mode", reason: "helper_not_running", power: "standby" } };
      if (path === "/api/ps4/rp/status") return { body: { registered: paired, users: [], session: "idle" } };
      return undefined;
    });
    await openScreen(page, "/connection", "Consoles");
    await expect(page.getByTestId("console-card-status")).toHaveText("In rest mode");
    const wake = page.getByRole("button", { name: "Wake & sign in" });
    if (!paired) {
      await expect(page.getByTestId("console-wake-missing")).toBeVisible();
      return expect(wake).toHaveCount(0);
    }
    const primary = () => page.getByRole("main").locator("a, button").evaluateAll((els) => els.filter((e) => e.className.includes("var(--accent-fill)")).map((e) => e.textContent?.trim()));
    await expect.poll(primary).toEqual(["Wake & sign in"]);
    await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
  });

test("a helper that stopped is sent from the card, and Add a PS4 steps back for it", async ({ page }) => {
  const { allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? NOT_RUNNING : undefined));
  await openScreen(page, "/connection", "Consoles");
  await expect(page.getByTestId("console-card-next").getByRole("button", { name: "Send helper" })).toBeVisible();
  await page.getByTestId("consoles-add-open").click();
  const sheet = page.getByRole("dialog", { name: "Add a PS4" });
  await sheet.getByLabel("Paste an invite link").fill("https://example.com");
  await expect(sheet.getByRole("alert")).toContainText("That isn't an invite link");
  await sheet.getByLabel("Paste an invite link").fill("ps4upload://console?n=Den&h=192.0.2.44");
  await expect(sheet.getByLabel("PS4 IP address")).toHaveValue("192.0.2.44");
  await sheet.getByRole("button", { name: "Add", exact: true }).click();
  await expect(sheet).toHaveCount(0);
  await expect(page.getByRole("article", { name: "Den" }).getByTestId("consoles-reach-home")).toContainText("192.0.2.44");
});

test("a PS4 whose helper has a new key is connected again once the person says it is theirs", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/502/);
  await seedConsole(page);
  let accepted: Record<string, unknown> | null = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/pair/forget") {
      accepted = bodyOf(req);
      return { body: { ok: true, had_key: true } };
    }
    if (path === "/api/ps4/status" && !accepted)
      return { status: 502, body: { error: "A different console answers at this address than the one met there before.", reason: "wrong_console" } };
    return undefined;
  });
  await openScreen(page, "/connection", "Consoles");
  const ask = page.getByTestId("console-new-key");
  await expect(ask).toContainText("has a new key");
  expect(accepted).toBeNull();
  await ask.getByRole("button", { name: "It's my PS4" }).click();
  await expect(page.getByTestId("console-chips")).toContainText("Firmware 9.00");
  await expect(ask).toHaveCount(0);
  expect(accepted).toEqual({ addr: TEST_PS4.addr });
  expect(errors).toEqual([]);
});
