// Settings in a real browser, against the made-up engine (fixtures/engine.ts): the theme, the
// language, the sections by address, the start folder and the settings backup. No engine runs and
// no PS4 is contacted.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const settings = (page: Page) =>
  page.evaluate(() => JSON.parse(window.localStorage.getItem("ps4upload.settings.v1") ?? "{}") as Record<string, unknown>);

test("the Dark theme is picked and kept", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/settings", "Settings");
  await page.getByTestId("theme-dark").click();
  await expect(page.getByTestId("theme-dark")).toHaveAttribute("aria-pressed", "true");
  await expect.poll(async () => (await settings(page)).theme).toBe("dark");
  await page.reload();
  await expect(page.getByTestId("theme-dark")).toHaveAttribute("aria-pressed", "true");
  expect(errors).toEqual([]);
});

test("another language changes the whole app and is kept", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await openScreen(page, "/settings", "Settings");
  await page.getByRole("combobox", { name: /Language|language/ }).first().selectOption("de");
  await expect(page.getByRole("heading", { level: 1, name: "Einstellungen", exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.localStorage.getItem("ps4upload.lang"))).toBe("de");
  await page.reload();
  await expect(page.getByRole("heading", { level: 1, name: "Einstellungen", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("an address opens its section, the older ones too, and a search with no match says so", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  const app = page.getByRole("tab", { name: "App", exact: true });
  const ps4 = page.getByRole("tab", { name: "This PS4", exact: true });
  for (const [address, heading] of [
    ["/settings?tab=sidebar", "Sidebar"],
    ["/settings?tab=messages", "Notifications"],
    ["/settings?tab=backup", "Data & reset"],
    ["/settings?tab=experimental", "Experimental"],
    ["/settings#tailscale", "Tailscale on this device"],
  ]) {
    await page.goto(`/#${address}`);
    await expect(app).toHaveAttribute("aria-selected", "true");
    await expect(page.getByRole("heading", { name: heading, exact: true }).first()).toBeInViewport();
  }
  await ps4.click();
  await expect(page).toHaveURL(/tab=ps4/);
  await expect(page.getByTestId("settings-ps4-name")).toContainText("192.0.2.10");
  await page.getByPlaceholder("Search settings").fill("zzzz no such setting");
  await expect(page.getByText("No setting matches your search.")).toBeVisible();
  // Choosing a tab ends the search.
  await app.click();
  await expect(page.getByRole("button", { name: "Export bundle" })).toBeVisible();
  // About is a page of its own.
  await page.goto("/#/settings?tab=about");
  await expect(page).toHaveURL(/faq\?tab=about/);
  expect(errors).toEqual([]);
});

test("This PS4 is about the PS4 picked at the top, and says so with none", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/settings?tab=ps4");
  await expect(page.getByText("No PS4 yet")).toBeVisible();
  await page.evaluate(() =>
    localStorage.setItem(
      "ps4upload.consoles.v1",
      JSON.stringify({ consoles: [{ addr: "192.0.2.10", name: "Den" }, { addr: "192.0.2.11", name: "Attic" }], selected: "192.0.2.10" }),
    ),
  );
  await page.reload();
  // (The app keeps a hidden screen for each PS4 it showed.)
  const name = page.getByTestId("settings-ps4-name").filter({ visible: true });
  await expect(name).toHaveText("Den (192.0.2.10)");
  // A link for another PS4 picks it for the whole app, and leaves the address.
  await page.goto("/#/settings?tab=ps4&console=192.0.2.11");
  await expect(name).toHaveText("Attic (192.0.2.11)");
  await expect(page).not.toHaveURL(/console=/);
  await page.getByRole("button", { name: "Fan threshold" }).click();
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem("ps4upload.consoles.v1") ?? "{}").selected)).toBe("192.0.2.11");
  await expect(page).toHaveURL(/\/console/);
  expect(errors).toEqual([]);
});

test("the start folder refuses a path without / and keeps a full one", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/#/settings");
  const field = page.getByRole("textbox", { name: /^Files opens in this folder/ });
  await field.fill("data/pkg");
  await expect(page.getByRole("alert")).toHaveText("Type a full path on the PS4 that starts with /, for example /data/pkg.");
  await expect(field).toHaveAttribute("aria-invalid", "true");
  await field.fill("/data/pkg");
  await field.press("Enter");
  await expect(page.getByText("Files opens in /data/pkg.")).toBeVisible();
  await expect.poll(async () => (await settings(page)).startFolder).toBe("/data/pkg");
  expect(errors).toEqual([]);
});

test("the settings backup is saved as a file and restored from it after asking", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/#/settings?tab=backup");
  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: "Export bundle" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toMatch(/^ps4upload-settings-\d{4}-\d{2}-\d{2}\.json$/);
  await expect(page.getByText("Settings saved to your downloads.")).toBeVisible();
  const text = readFileSync(await file.path(), "utf8");
  const backup = JSON.parse(text) as { app: string; items: Record<string, string> };
  expect(backup.app).toBe("ps4upload-settings");
  expect(backup.items["ps4upload.consoles.v1"]).toContain("192.0.2.10");

  await page.getByTestId("backup-file").setInputFiles({ name: "backup.json", mimeType: "application/json", buffer: Buffer.from(text) });
  const dialog = page.getByRole("dialog", { name: "Replace your settings?" });
  await dialog.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("Settings restored. The app reloads to use them.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a file that isn't a settings backup is refused", async ({ page }) => {
  const { errors } = watchErrors(page);
  await mockEngine(page);
  await page.goto("/#/settings?tab=backup");
  await page.getByTestId("backup-file").setInputFiles({ name: "notes.json", mimeType: "application/json", buffer: Buffer.from("not json") });
  await expect(page.getByText("This file can't be read as a settings backup.")).toBeVisible();
  await page.getByTestId("backup-file").setInputFiles({ name: "other.json", mimeType: "application/json", buffer: Buffer.from('{"app":"other"}') });
  await expect(page.getByText("This file isn't a PS4Upload settings backup.")).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Play Room settings: where invites work and the router's port are saved in the engine", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const saved: Record<string, unknown>[] = [];
  const now = { internet_invites: true, invites: "anywhere", upnp: true, port: 50123, video_track: true, play_discovery: true };
  await mockEngine(page, (path, req) => {
    if (path === "/api/join/settings") {
      const b = bodyOf(req);
      saved.push(b);
      Object.assign(now, b);
      return { body: { ok: true } };
    }
    if (path === "/api/join") return { body: { open: false, guests: [], settings: now } };
    return undefined;
  });
  await openScreen(page, "/settings", "Settings");
  const card = page.getByTestId("play-room-settings");
  await card.getByRole("radio", { name: "Only on my Wi-Fi" }).click();
  await expect(card.getByTestId("pt-check")).toHaveCount(0);
  await card.getByTestId("pt-set-port-input").fill("80");
  await expect(card.getByText("Use a number from 1024 to 65535.")).toBeVisible();
  await card.getByTestId("pt-set-port-input").fill("50200");
  await card.getByTestId("pt-set-port-save").click();
  await expect(card.getByText("Saved. It takes effect the next time PS4Upload starts.")).toBeVisible();
  expect(saved).toEqual([
    { addr: "192.0.2.10", invites: "wifi", internet_invites: false },
    { addr: "192.0.2.10", port: 50200 },
  ]);
  expect(errors).toEqual([]);
});
