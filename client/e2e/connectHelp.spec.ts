// A PS4 that does not answer, or answers without its helper, against the made-up engine
// (fixtures/engine.ts): each screen has the press that helps, a PS4 at a new address is updated and
// not added twice, and Connection has one main button. No engine runs and no PS4 is contacted.
import { expect, test } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const NOT_RUNNING = { status: 502, body: { error: "nothing answers on port 9130", reason: "helper_not_running" } };

test("a screen that needs the helper sends it from there", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  let up = false;
  const asked = await mockEngine(page, (path) => {
    if (path === "/api/payload/send") {
      up = true;
      return { body: { ok: true, bytes: 1, helper: true } };
    }
    if (!up && (path === "/api/ps4/status" || path === "/api/ps4/users")) return NOT_RUNNING;
    return undefined;
  });
  await openScreen(page, "/accounts", "Accounts");
  const main = page.getByRole("main");
  await expect(main.getByRole("link", { name: "Open Connection" }).first()).toBeVisible();
  expect(asked).not.toContain("/api/payload/send");
  await main.getByRole("button", { name: "Send helper" }).first().click();
  // It answers: the screen reads again by itself, with nothing else to press.
  await expect(main.getByText("Player").first()).toBeVisible({ timeout: 15000 });
  await expect(main.getByRole("link", { name: "Open Connection" })).toHaveCount(0);
  expect(asked.filter((p) => p === "/api/payload/send")).toHaveLength(1);
  expect(errors).toEqual([]);
});

test("a saved PS4 found at a new address is updated, not added a second time", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 502/);
  await seedConsole(page);
  await page.addInitScript((addr) => window.localStorage.setItem("ps4upload.console_ids.v1", JSON.stringify({ [addr]: "A1B2C3D4E5F6" })), TEST_PS4.addr);
  const at = "192.0.2.77";
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/status" && !req.url().includes(at)) return NOT_RUNNING;
    if (path === "/api/consoles/discover") return { body: { consoles: [{ addr: at, name: "PS4-123", host_id: "A1B2C3D4E5F6", helper_running: true }] } };
    return undefined;
  });
  await openScreen(page, "/connection", "Consoles");
  await page.getByTestId("consoles-add-open").click();
  const row = page.getByTestId("found-consoles").getByRole("listitem");
  await expect(row).toContainText(`This is ${TEST_PS4.name}, at a new address (it was ${TEST_PS4.addr}).`);
  await expect(row.getByRole("button", { name: "Add", exact: true })).toHaveCount(0);
  await row.getByRole("button", { name: "Update address" }).click();
  // Its card is at the new address, and the sheet is gone.
  await expect(page.getByTestId("consoles-reach-home")).toContainText(at);
  await expect(page.getByTestId("consoles-add")).toHaveCount(0);
  const saved = await page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.consoles.v1") ?? "{}"));
  expect(saved).toEqual({ consoles: [{ addr: at, name: TEST_PS4.name }], selected: at });
  expect(errors).toEqual([]);
});

for (const width of [1280, 390]) {
  test(`Connection has one main button at ${width} px, with a PS4 whose helper is off and with none`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await mockEngine(page, (path) => (path === "/api/ps4/status" ? NOT_RUNNING : undefined));
    const main = page.getByRole("main").locator("a, button").filter({ visible: true });
    const primary = () => main.evaluateAll((els) => els.filter((e) => e.className.includes("var(--accent-fill)")).map((e) => e.textContent?.trim()));
    await openScreen(page, "/connection", "Consoles");
    // None yet: the sheet is open by itself, over the one button that opens it again.
    await expect.poll(primary).toEqual(["Add a PS4"]);
    await page.getByLabel("PS4 IP address").fill(TEST_PS4.addr);
    await page.getByRole("button", { name: "Add", exact: true }).click();
    await expect.poll(primary).toEqual(["Send helper"]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  });
}
