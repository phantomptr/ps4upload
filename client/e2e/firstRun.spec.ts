// The setup steps (/first-run) in a real browser, against the made-up engine (fixtures/engine.ts):
// a wrong address, PS4s found on the network (and none), a helper already running, and a send
// that failed. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { FAILED_500, INTERNAL, TEST_PS4, mockEngine, openScreen, watchErrors } from "./fixtures/engine";

async function toStepThree(page: Page): Promise<void> {
  await openScreen(page, "/first-run", "Set up a PS4");
  await page.getByLabel("The PS4 is jailbroken and GoldHEN is running").check();
}

test("the steps open one at a time, the first one current", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/first-run", "Set up a PS4");
  await expect(page.getByRole("region", { name: "Step 1: Jailbreak the PS4 and start GoldHEN" })).toHaveAttribute("aria-current", "step");
  await expect(page.getByLabel("PS4 IP address")).toHaveCount(0);
  await page.getByLabel("The PS4 is jailbroken and GoldHEN is running").check();
  await expect(page.getByRole("region", { name: "Step 3: Add your PS4" })).toHaveAttribute("aria-current", "step");
  // The ELF loader's port is picked for you.
  await expect(page.getByLabel(/^9021: ELF loader/)).toBeChecked();
  expect(errors).toEqual([]);
});

test("an empty or wrong address is refused in plain words", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await toStepThree(page);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("Type the PS4's IP address.");
  await page.getByLabel("PS4 IP address").fill("not an address");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("That doesn't look like an IP address. It looks like 192.168.1.50.");
  await expect(page.getByLabel("PS4 IP address")).toHaveAttribute("aria-invalid", "true");
  expect(errors).toEqual([]);
});

test("Find PS4s lists the ones on the network, and one is added from the list", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) =>
    path === "/api/consoles/discover" ? { body: { consoles: [{ addr: TEST_PS4.addr, name: "PS4-123" }] } } : undefined,
  );
  await toStepThree(page);
  await page.getByRole("button", { name: "Find PS4s" }).click();
  await expect(page.getByText(`PS4-123 · ${TEST_PS4.addr}`)).toBeVisible();
  await page.getByRole("listitem").filter({ hasText: TEST_PS4.addr }).getByRole("button", { name: "Add" }).click();
  await expect(page.getByText("Added:")).toBeVisible();
  const saved = await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.consoles.v1") ?? "{}"));
  expect(saved).toMatchObject({ selected: TEST_PS4.addr });
  expect(errors).toEqual([]);
});

test("no PS4 found on the network says what to check", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page, (path) => (path === "/api/consoles/discover" ? { body: { consoles: [] } } : undefined));
  await toStepThree(page);
  await page.getByRole("button", { name: "Find PS4s" }).click();
  await expect(page.getByText("No PS4 found. Check that it is on and on the same network, or add it by its IP address.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a helper already running skips straight to ready", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await toStepThree(page);
  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByText("The helper is running on this PS4.")).toBeVisible();
  await expect(page.getByTestId("firstrun-ready")).toContainText("Your PS4 is ready.");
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
  await toStepThree(page);
  await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await page.getByRole("button", { name: "Send helper" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "Couldn't send the helper." })).toBeVisible();
  await expect(page.getByTestId("firstrun-ready")).toHaveCount(0);
  expect(errors).toEqual([]);
});
