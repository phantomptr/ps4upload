// The setup steps (/first-run) in a real browser, against the made-up engine (fixtures/engine.ts):
// PS4s found by themselves (and none), a wrong address, a helper already running, and a send that
// failed. No engine runs and no PS4 is contacted. Meeting a PS4 another device uses: sharedPs4.spec.
import { expect, test, type Page } from "@playwright/test";
import { FAILED_500, INTERNAL, TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

async function addTyped(page: Page): Promise<void> {
  await openScreen(page, "/first-run", "Set up a PS4");
  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  // Not the Add of a PS4 found on the network.
  await page.locator('button[type="submit"]').filter({ hasText: /^Add$/ }).click();
}

test("adding the PS4 opens the rest of the steps", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? { body: { ok: false } } : undefined));
  await openScreen(page, "/first-run", "Set up a PS4");
  await expect(page.getByRole("region", { name: "Step 1: Add your PS4" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
  await addTyped(page);
  // Nothing to tick off first: what runs there, and the send, are both open.
  await expect(page.getByRole("region", { name: "Step 2: What runs on your PS4?" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByRole("region", { name: "Step 3: Send the helper" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByRole("button", { name: "Send helper" })).toBeEnabled();
  // No port to pick: the helper goes to the ELF loader.
  await expect(page.getByRole("radio", { name: /9090/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("an empty or wrong address is refused in plain words", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/first-run", "Set up a PS4");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("Type the PS4's IP address.");
  await page.getByLabel("PS4 IP address").fill("not an address");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("That doesn't look like an IP address. It looks like 192.168.1.50.");
  await expect(page.getByLabel("PS4 IP address")).toHaveAttribute("aria-invalid", "true");
  expect(errors).toEqual([]);
});

test("it looks for PS4s by itself, and one whose helper does not run is added from the list", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => {
    if (path === "/api/consoles/discover") return { body: { consoles: [{ addr: TEST_PS4.addr, name: "PS4-123", helper_running: false }] } };
    if (path === "/api/ps4/status") return { body: { ok: false } };
    return undefined;
  });
  await openScreen(page, "/first-run", "Set up a PS4");
  const row = page.getByTestId("found-consoles").getByRole("listitem");
  await expect(row).toContainText(`PS4-123 · ${TEST_PS4.addr}`);
  await expect(row).toContainText("Its helper isn't running yet");
  await row.getByRole("button", { name: "Add" }).click();
  await expect(page.getByText("Added:")).toBeVisible();
  await expect(page.getByTestId("loader-host")).toBeVisible();
  const saved = await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.consoles.v1") ?? "{}"));
  expect(saved).toMatchObject({ selected: TEST_PS4.addr });
  expect(errors).toEqual([]);
});

test("no PS4 found on the network says what to check", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => (path === "/api/consoles/discover" ? { body: { consoles: [] } } : undefined));
  await openScreen(page, "/first-run", "Set up a PS4");
  await expect(page.getByText("No PS4 found. Check that it is on and on the same network, or add it by its IP address.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("an engine that knows no home network to look on says that, not that the PS4 is off", async ({ page }) => {
  await mockEngine(page, (path) => (path === "/api/consoles/discover" ? { body: { consoles: [], swept: [] } } : undefined));
  await openScreen(page, "/first-run", "Set up a PS4");
  await expect(page.getByText("knows no home network to look on")).toBeVisible();
  await expect(page.getByText("Check that it is on", { exact: false })).toHaveCount(0);
});

test("a helper already running at a typed address skips straight to ready", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await addTyped(page);
  await expect(page.getByTestId("firstrun-ready")).toContainText("Your PS4 is ready.");
  await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
  await expect(page.getByTestId("loader-host")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a helper send that failed is said plainly", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(FAILED_500);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return { body: { ok: false } };
    if (path === "/api/payload/send") return INTERNAL;
    return undefined;
  });
  await addTyped(page);
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByRole("region", { name: "Step 3: Send the helper" }).getByRole("alert")).toContainText("Couldn't send the helper.");
  await expect(page.getByTestId("firstrun-ready")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("what runs on the PS4 decides the steps shown, and where the send ends", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return { body: { ok: false } };
    if (path === "/api/consoles/discover") return { body: { consoles: [{ addr: TEST_PS4.addr, name: "PS4-123", firmware: "9.00", helper_running: false }] } };
    if (path === "/api/payload/send") return { status: 502, body: { error: "connection refused", reason: "loader_closed" } };
    return undefined;
  });
  await addTyped(page);
  const step = page.getByRole("region", { name: "Step 2: What runs on your PS4?" });
  await step.getByLabel("Not sure").check();
  await expect(step).toContainText("nexHEN shows ★ nexHEN Toolbox in the PS4's Settings");
  await step.getByLabel("GoldHEN", { exact: true }).check();
  await expect(step).toContainText("turn on the BinLoader server");
  await step.getByLabel("nexHEN", { exact: true }).check();
  await expect(step).toContainText("Nothing to start");
  await page.getByRole("button", { name: "Send helper" }).click();
  // With nexHEN there is no ELF loader for the app to start.
  await expect(page.getByTestId("loader-closed")).toContainText("With nexHEN: wait until its notifications stop");
  await expect(page.getByRole("button", { name: "Start the ELF loader with GoldHEN" })).toHaveCount(0);
  await step.getByLabel("GoldHEN", { exact: true }).check();
  await expect(page.getByRole("button", { name: "Start the ELF loader with GoldHEN" })).toBeEnabled();
  expect(errors).toEqual([]);
});

test("from nothing to a running helper with GoldHEN: Add, GoldHEN, Send helper", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  let loader = false;
  let up = false;
  const kept = { tag: "v0.7", file: "elfldr.elf", path: "/data/payloads/elfldr/v0.7/elfldr.elf", size: 1, downloaded_at: 1 };
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return up ? undefined : { body: { ok: false } };
    if (path === "/api/consoles/discover") return { body: { consoles: [{ addr: TEST_PS4.addr, name: "PS4-123", firmware: "9.00", helper_running: false }] } };
    if (path === "/api/payloads/sources") return { body: { sources: [{ id: "elfldr", name: "elfldr", current: kept, versions: [] }] } };
    if (path === "/api/ps4/payloads/send") {
      loader = true;
      return { body: { ok: true, bytes: 1, port: 9090 } };
    }
    if (path === "/api/payload/send") {
      if (!loader) return { status: 502, body: { error: "connection refused", reason: "loader_closed" } };
      up = true;
      return { body: { ok: true, bytes: 1, helper: true } };
    }
    return undefined;
  });
  await openScreen(page, "/first-run", "Set up a PS4");
  await page.getByTestId("found-consoles").getByRole("button", { name: "Add" }).click();
  await page.getByLabel("GoldHEN", { exact: true }).check();
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByTestId("firstrun-ready")).toBeVisible({ timeout: 20000 });
  expect(errors).toEqual([]);
});

test("GoldHEN on a firmware no ELF loader knows: the step says to use nexHEN", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/status") return { body: { ok: false } };
    if (path === "/api/consoles/discover") return { body: { consoles: [{ addr: TEST_PS4.addr, name: "PS4-123", firmware: "14.50", helper_running: false }] } };
    return undefined;
  });
  await addTyped(page);
  await page.getByLabel("GoldHEN", { exact: true }).check();
  await expect(page.getByTestId("firstrun-runs")).toContainText("Use nexHEN instead");
  expect(errors).toEqual([]);
});

test("once it is ready, GoldHEN's own start of the ELF loader is one press away", async ({ page }) => {
  const { errors } = watchErrors(page);
  let up = false;
  const uploads: Record<string, unknown>[] = [];
  const kept = { tag: "v0.7", file: "elfldr.elf", path: "/data/payloads/elfldr/v0.7/elfldr.elf", size: 1, downloaded_at: 1 };
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/status") return { body: up ? { ok: true, paired: true, version: "0.0.36", firmware: "9.00" } : { ok: false } };
    if (path === "/api/payload/send") {
      up = true;
      return { body: { ok: true, bytes: 1, helper: true } };
    }
    if (path === "/api/payloads/sources") return { body: { sources: [{ id: "elfldr", name: "elfldr", host: "github.com", owner: "o", repo: "elfldr", current: kept, versions: [] }] } };
    if (path === "/api/transfers" && req.method() === "POST") {
      uploads.push(bodyOf(req));
      return { body: { id: "t1" } };
    }
    return undefined;
  });
  await addTyped(page);
  await page.getByLabel("GoldHEN", { exact: true }).check();
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByTestId("firstrun-ready")).toBeVisible({ timeout: 15000 });
  await expect(page.getByTestId("goldhen-autorun")).toContainText("Add to AutoRun queue");
  await page.getByRole("button", { name: "Put the ELF loader in /data/payloads" }).click();
  await expect(page.getByTestId("goldhen-autorun").getByRole("status")).toBeVisible();
  expect(uploads).toHaveLength(1);
  expect(uploads[0]).toMatchObject({ addr: TEST_PS4.addr, src: kept.path, dest: "/data/payloads" });
  expect(errors).toEqual([]);
});

test("a wrong address is changed in place, and the PS4 taken off the list leaves nothing behind", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? { body: { ok: false } } : undefined));
  await addTyped(page);
  await page.getByRole("button", { name: "Change address" }).click();
  // The steps' own field: Connection, opened below, stays alive behind them with another.
  const field = page.getByRole("region", { name: "Step 1: Add your PS4" }).getByLabel("PS4 IP address");
  await expect(field).toHaveValue(TEST_PS4.addr);
  const list = () => page.evaluate(() => (JSON.parse(window.localStorage.getItem("ps4upload.consoles.v1") ?? "{}") as { consoles: { addr: string }[] }).consoles.map((c) => c.addr));
  expect(await list()).toEqual([]);
  await field.fill("192.0.2.20");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByText("Added:")).toContainText("192.0.2.20");
  expect(await list()).toEqual(["192.0.2.20"]);
  // Taken off on Connection: the steps start over, with nothing of it.
  await page.goto("/#/connection");
  await page.getByTestId("console-card").getByRole("button", { name: "Options for PS4" }).click();
  await page.getByTestId("console-forget").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Forget" }).click();
  await page.getByRole("link", { name: "Set up step by step" }).first().click();
  await expect(page.getByRole("region", { name: "Step 1: Add your PS4" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByText("Added:")).toHaveCount(0);
  await expect(field).toHaveValue("");
  expect(errors).toEqual([]);
});

test("a second PS4 goes on with its own steps", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? { body: { ok: false } } : undefined));
  await openScreen(page, "/first-run", "Set up a PS4");
  await page.getByLabel("PS4 IP address").fill("192.0.2.11");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByText("Added:")).toContainText("192.0.2.11");
  await expect(page.getByRole("region", { name: "Step 2: What runs on your PS4?" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByRole("button", { name: "Send helper" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("the helper's own port is on the PS4's card, and is not kept for one added again", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await openScreen(page, "/connection", "Consoles");
  const row = page.getByTestId("loader-port-row");
  await expect(row).toContainText("Loader port9021");
  await page.getByTestId("loader-port-row-toggle").click();
  await expect(row.getByRole("radio", { name: /9090/ })).toHaveCount(0);
  await row.getByLabel("Another port").check();
  // Nothing it is on its way to a number (909) is saved.
  await row.getByLabel("Port number").pressSequentially("9090");
  await expect(row).toContainText("Don't send the helper itself to port 9090");
  await row.getByLabel("Port number").press("Enter");
  await expect(row).toContainText("Loader port9021");
  await row.getByLabel("Port number").fill("9100");
  await row.getByLabel("Port number").press("Enter");
  await expect(row).toContainText("Loader port9100");
  await page.getByTestId("console-card").getByRole("button", { name: `Options for ${TEST_PS4.name}` }).click();
  await page.getByTestId("console-forget").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Forget" }).click();
  await page.getByTestId("consoles-add-open").click();
  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(row).toContainText("Loader port9021");
  expect(errors).toEqual([]);
});
