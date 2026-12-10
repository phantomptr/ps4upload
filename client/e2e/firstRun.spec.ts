// The setup steps (/first-run) in a real browser, against the made-up engine (fixtures/engine.ts):
// PS4s found by themselves (and none), a wrong address, a helper already running, and a send that
// failed. No engine runs and no PS4 is contacted. Meeting a PS4 another device uses: sharedPs4.spec.
import { expect, test, type Page } from "@playwright/test";
import { FAILED_500, INTERNAL, TEST_PS4, mockEngine, openScreen, watchErrors } from "./fixtures/engine";

async function addTyped(page: Page): Promise<void> {
  await openScreen(page, "/first-run", "Set up a PS4");
  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  await page.getByRole("button", { name: "Add", exact: true }).click();
}

test("the steps open one at a time, adding the PS4 first", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => (path === "/api/ps4/status" ? { body: { ok: false } } : undefined));
  await openScreen(page, "/first-run", "Set up a PS4");
  await expect(page.getByRole("region", { name: "Step 1: Add your PS4" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByLabel("The PS4 is jailbroken and GoldHEN is running")).toHaveCount(0);
  await addTyped(page);
  await expect(page.getByRole("region", { name: "Step 2: Jailbreak the PS4 and start GoldHEN" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
  await page.getByLabel("The PS4 is jailbroken and GoldHEN is running").check();
  await expect(page.getByRole("region", { name: "Step 4: Send the helper" })).toHaveAttribute("aria-current", "step");
  // The ELF loader's port is picked for you.
  await expect(page.getByLabel(/^9021: ELF loader/)).toBeChecked();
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
  await expect(page.getByLabel("The PS4 is jailbroken and GoldHEN is running")).toBeVisible();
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

test("a helper already running at a typed address skips straight to ready", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await addTyped(page);
  await expect(page.getByTestId("firstrun-ready")).toContainText("Your PS4 is ready.");
  await expect(page.getByRole("button", { name: "Send helper" })).toHaveCount(0);
  await expect(page.getByLabel("The PS4 is jailbroken and GoldHEN is running")).toHaveCount(0);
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
  await page.getByLabel("The PS4 is jailbroken and GoldHEN is running").check();
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "Couldn't send the helper." })).toBeVisible();
  await expect(page.getByTestId("firstrun-ready")).toHaveCount(0);
  expect(errors).toEqual([]);
});
