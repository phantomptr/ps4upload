// The Ask bar (Ctrl/Cmd+K): a sentence becomes a card that says what will happen, and nothing
// happens before its button is pressed. Against the made-up engine; no console is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

async function open(page: Page, more?: Parameters<typeof mockEngine>[1]) {
  await seedConsole(page);
  const asked = await mockEngine(page, more);
  await page.goto("/#/home");
  await expect(page.getByRole("heading", { level: 1, name: "Home", exact: true })).toBeVisible();
  await page.keyboard.press("Control+k");
  const field = page.getByRole("combobox");
  await expect(field).toBeFocused();
  return { asked, field };
}

test("a question is answered in place", async ({ page }) => {
  const { errors } = watchErrors(page);
  const { field } = await open(page);
  await field.fill("how much space is left?");
  await expect(page.getByTestId("ask-space")).toContainText(`Space on ${TEST_PS4.name}`);
  await expect(page.getByTestId("ask-answer")).toContainText("free of");
  await field.fill("how hot is it");
  await expect(page.getByTestId("ask-temps").getByTestId("ask-answer")).toContainText("54 °C");
  expect(errors).toEqual([]);
});

test("rest mode waits for the button, a restart is asked twice", async ({ page }) => {
  const sent: string[] = [];
  page.on("request", (r) => {
    if (r.method() === "POST" && new URL(r.url()).pathname === "/api/ps4/power") sent.push(r.postData() ?? "");
  });
  const { field } = await open(page, (path) => (path === "/api/ps4/power" ? { body: { ok: true } } : undefined));
  await field.fill("put it in rest mode");
  const rest = page.getByTestId("ask-rest");
  await expect(rest).toContainText(`Put ${TEST_PS4.name} in rest mode`);
  // Enter in the field goes to the button; it does not press it.
  await page.keyboard.press("Enter");
  await expect(rest.getByRole("button", { name: "Rest mode" })).toBeFocused();
  expect(sent).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(rest).toContainText("going into rest mode");
  expect(sent.map((s) => JSON.parse(s) as unknown)).toEqual([{ addr: TEST_PS4.addr, op: "rest" }]);

  await field.fill("restart the ps4");
  const again = page.getByTestId("ask-restart");
  await expect(again).toContainText("ends the jailbreak");
  await again.getByRole("button", { name: "Restart" }).click();
  expect(sent).toHaveLength(1);
  await again.getByRole("button", { name: "Restart: are you sure?" }).click();
  await expect(again).toContainText("is restarting");
  expect(sent).toHaveLength(2);
});

test("a word that is no task searches as before", async ({ page }) => {
  const { field } = await open(page);
  await field.fill("settings");
  await expect(page.getByTestId("ask-cards")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Settings", exact: true })).toBeVisible();
});

test("a pointer that only rests where the results appear picks none of them", async ({ page }) => {
  const { field } = await open(page);
  await field.fill("settings");
  const rows = page.getByRole("option");
  const last = (await rows.last().boundingBox())!;
  await page.keyboard.press("Escape");
  await page.mouse.move(last.x + 40, last.y + last.height / 2);
  await page.keyboard.press("Control+k");
  await field.fill("settings");
  await expect(rows.first()).toHaveAttribute("aria-selected", "true");
  await page.waitForTimeout(300);
  await expect(rows.first()).toHaveAttribute("aria-selected", "true");
  // One that moves does.
  await page.mouse.move(last.x + 60, last.y + last.height / 2, { steps: 3 });
  await expect(rows.last()).toHaveAttribute("aria-selected", "true");
});

test("a game that nobody has is said, and nothing is offered", async ({ page }) => {
  const { field } = await open(page);
  await field.fill("install Bloodborne");
  await expect(page.getByTestId("ask-no-game")).toContainText("bloodborne");
  await expect(page.getByTestId("ask-go")).toHaveCount(0);
});

test("it fits on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/#/home");
  await expect(page.getByRole("heading", { level: 1, name: "Home", exact: true })).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox").fill("shut down the ps4");
  await expect(page.getByTestId("ask-shutdown")).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
});

test("a page asked for on another PS4 opens there, not the page last used with it", async ({ page }) => {
  const other = { addr: "192.0.2.20", name: "Bedroom" };
  await page.addInitScript(
    ([a, b]) => {
      localStorage.setItem("ps4upload.consoles.v1", JSON.stringify({ consoles: [a, b], selected: a.addr }));
      // Settings: a switch goes back to the page last used there.
      localStorage.setItem("ps4upload.console_switch", "last");
      localStorage.setItem("ps4upload.console_routes.v1", JSON.stringify({ [b.addr]: { route: "/files", at: 1 } }));
    },
    [TEST_PS4, other],
  );
  await mockEngine(page, (path) =>
    path === "/api/ps4/games" ? { body: { games: [{ title_id: "CUSA00001", name: "Harbor Lights", version: "01.00", size: 1 }] } } : undefined,
  );
  await page.goto("/#/games");
  await expect(page.getByText("Harbor Lights").first()).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: /just say it/ }).fill("play Harbor Lights on Bedroom");
  const card = page.getByTestId("ask-play");
  await card.getByRole("button").last().click();
  await expect(page.getByRole("combobox", { name: /just say it/ })).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => location.hash)).toMatch(/^#\/games\/CUSA00001/);
  // And it stays there: the switch has landed.
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => location.hash)).toMatch(/^#\/games\/CUSA00001/);
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem("ps4upload.consoles.v1") ?? "{}").selected)).toBe(other.addr);
});
