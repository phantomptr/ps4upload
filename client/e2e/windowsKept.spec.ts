// A window left open on a page (Back, or a press on another page): what it holds is there on the
// way back, or it is closed; never there without working.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

/** To Home and back inside the app: a page that is left stays mounted, hidden. */
async function awayAndBack(page: Page, route: string, title: string): Promise<void> {
  await openScreen(page, "/home", "Home");
  await openScreen(page, route, title);
}

test("unpacking an archive keeps its password when another page was looked at", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 422/);
  await seedConsole(page);
  const passwords: unknown[] = [];
  await mockEngine(page, (path, req) => {
    if (path !== "/api/transfers/archive/check") return undefined;
    const password = (req.postDataJSON() as { password?: string }).password;
    passwords.push(password);
    if (password !== "pw") return { status: 422, body: { error: "a password", reason: "archive_password_required" } };
    return { body: { format: "rar", files: 3, bytes: 1024, free_bytes: 1e12, fits: true, left_out: 0 } };
  });
  await openScreen(page, "/send", "Upload & Install");
  const field = page.getByPlaceholder("Full path of a file or folder");
  if (!(await field.isVisible())) await page.getByText("Or type a path on the engine's computer").click();
  await field.fill("/pc/Files.rar");
  await page.getByTestId("install-drop-zone").getByRole("button", { name: "Add to the list" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Extract" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.locator('input[type="password"]').fill("pw");
  await dialog.locator('input[type="password"]').press("Enter");
  await expect.poll(() => passwords).toEqual([undefined, "pw"]);
  await expect(dialog.locator('input[type="password"]')).toHaveCount(0);

  await awayAndBack(page, "/send", "Upload & Install");
  await expect(dialog).toBeVisible();
  await page.waitForTimeout(300);
  await expect(dialog.locator('input[type="password"]')).toHaveCount(0);
  expect(passwords).toEqual([undefined, "pw"]);
  expect(errors).toEqual([]);
});

test("a folder window left open is closed on the way back, and opens again", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => (path === "/api/schedules" ? { body: { tz_offset_min: 0, tasks: [] } } : undefined));
  await openScreen(page, "/settings", "Settings");
  await page.getByRole("button", { name: "Add an automation" }).click();
  const form = page.getByTestId("automation-form");
  await form.getByLabel("Install new packages from a folder").check();
  const choose = form.getByRole("button", { name: /^Choose/ });
  await choose.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();

  await awayAndBack(page, "/settings", "Settings");
  await expect(choose).toBeVisible();
  await expect(dialog).toHaveCount(0);
  await choose.click();
  await expect(dialog).toBeVisible();
  expect(errors).toEqual([]);
});
