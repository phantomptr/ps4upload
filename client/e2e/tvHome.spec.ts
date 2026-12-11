// TV mode's home in a real browser, against the made-up engine (fixtures/engine.ts): no PS4 yet, a
// PS4 not set up for Remote Play, switching between two PS4s, and the big buttons to the main
// screens. No engine runs and no PS4 is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

async function tvOn(page: Page): Promise<void> {
  await page.addInitScript(() => window.localStorage.setItem("ps4upload.tv_mode.v1", "on"));
}

const PAIRED = (path: string) =>
  path === "/api/ps4/rp/status" ? { body: { registered: true, nickname: "PS4-123", session: "idle" } } : undefined;

test("with no PS4, TV home offers to add one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await tvOn(page);
  await mockEngine(page);
  await page.goto("/");
  await expect(page.getByTestId("tv-console-name")).toHaveText("No PS4 yet");
  await expect(page.getByTestId("tv-console-state")).toHaveText("Add your PS4 to play it on this screen.");
  await page.getByTestId("tv-add").click();
  await expect(page.getByRole("heading", { level: 1 })).not.toHaveText("No PS4 yet");
  await expect(page.getByTestId("tv-home")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a PS4 not paired for Remote Play offers the setup", async ({ page }) => {
  const { errors } = watchErrors(page);
  await tvOn(page);
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/");
  await expect(page.getByTestId("tv-console-state")).toHaveText("Not set up for Remote Play yet.");
  await expect(page.getByTestId("tv-setup")).toHaveText("Set up Remote Play");
  await expect(page.getByTestId("tv-play")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a paired PS4 is ready, and each big button opens its screen with a way back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await tvOn(page);
  await seedConsole(page);
  await mockEngine(page, PAIRED);
  await page.goto("/");
  await expect(page.getByTestId("tv-console-state")).toHaveText("Ready for Remote Play. A PS4 in rest mode is woken first.");
  for (const [id, title] of [
    ["tv-go-install", "Upload & Install"],
    ["tv-go-games", "Games"],
    ["tv-go-files", "Files"],
    ["tv-go-settings", "Settings"],
  ] as const) {
    await page.getByTestId(id).click();
    await expect(page.getByRole("heading", { level: 1, name: title, exact: true })).toBeVisible();
    // The main screens are the full app, with a bar back to TV mode.
    await page.getByTestId("tv-return").click();
    await expect(page.getByTestId("tv-home")).toBeVisible();
  }
  expect(errors).toEqual([]);
});

test("with two PS4s, Switch PS4 picks the other one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await tvOn(page);
  const other = { addr: "192.0.2.20", name: "Bedroom" };
  await page.addInitScript(
    ([a, b]) => window.localStorage.setItem("ps4upload.consoles.v1", JSON.stringify({ consoles: [a, b], selected: a.addr })),
    [TEST_PS4, other] as const,
  );
  await mockEngine(page, PAIRED);
  await page.goto("/");
  await expect(page.getByTestId("tv-console-name")).toHaveText(TEST_PS4.name);
  await page.getByTestId("tv-switch").click();
  const list = page.getByTestId("tv-console-list");
  await expect(list.getByTestId(`tv-console-${TEST_PS4.addr}`)).toHaveAttribute("aria-current", "true");
  await list.getByTestId(`tv-console-${other.addr}`).click();
  // The first PS4's screen is kept, hidden, behind this one.
  await expect(page.getByTestId("tv-console-name").filter({ visible: true })).toHaveText(other.name);
  expect(errors).toEqual([]);
});

test("a single PS4 has no Switch PS4 button", async ({ page }) => {
  const { errors } = watchErrors(page);
  await tvOn(page);
  await seedConsole(page);
  await mockEngine(page, PAIRED);
  await page.goto("/");
  await expect(page.getByTestId("tv-play")).toBeVisible();
  await expect(page.getByTestId("tv-switch")).toHaveCount(0);
  expect(errors).toEqual([]);
});
