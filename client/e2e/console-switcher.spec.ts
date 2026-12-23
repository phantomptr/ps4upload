// The console switcher (layout/ConsoleSwitcher): the sidebar's list, its badges when folded, and a
// phone's top bar. Against the made-up engine; no console is contacted.
//
// SWITCHER_SHOTS_DIR=<dir> also saves screenshots there.
import { expect, test, type Page } from "@playwright/test";
import { A, B, C, EIGHT, mockConsoles, saved, seedConsoles, seedUpload, shownAddrs, switcher, type Ps4 } from "./fixtures/consoles";
import { openScreen, watchErrors } from "./fixtures/engine";

const REST = /status of 502/;

async function shot(page: Page, name: string) {
  const dir = process.env.SWITCHER_SHOTS_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png`, animations: "disabled" });
}

async function start(page: Page, consoles: Ps4[], route = "/faq", title = "Help") {
  const { errors, allow } = watchErrors(page);
  allow(REST);
  await seedConsoles(page, consoles);
  const asked = await mockConsoles(page);
  await openScreen(page, route, title);
  await expect(switcher(page, consoles[0])).toHaveAttribute("aria-current", "true");
  return { errors, asked };
}

const options = (page: Page, c: Ps4) => page.getByRole("button", { name: `Options for ${c.name}` }).and(page.locator(":visible"));
const menu = (page: Page) => page.getByTestId("console-menu");
const now = (page: Page, c: Ps4) => switcher(page, c).getByTestId("console-now");
const wider = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
/** The scroll area of the screen on show. */
const screen = (page: Page) => page.locator("[data-scroll-root]:visible");

test("one PS4: it is named once, with nothing to switch to", async ({ page }) => {
  const { errors } = await start(page, [A]);
  expect(await shownAddrs(page)).toEqual([A.addr]);
  await expect(page.getByText(A.name!, { exact: true }).and(page.locator(":visible"))).toHaveCount(1);
  expect(errors).toEqual([]);
});

test("no PS4 yet: the sidebar and a phone's bar offer to add one, at the address field", async ({ page }) => {
  await mockConsoles(page);
  await openScreen(page, "/faq", "Help");
  await page.locator("[data-testid=roster-add]:visible").click();
  const field = page.getByRole("textbox", { name: "PS4 IP address" });
  await expect(field).toBeFocused();
  // Handled once: the address says no more than where it is.
  await expect(page).toHaveURL(/#\/connection$/);
  await page.setViewportSize({ width: 360, height: 800 });
  await expect(page.locator("[data-top-bar]").getByText("PS4Upload", { exact: true })).toBeVisible();
  await expect(page.locator("[data-top-bar]").getByRole("button", { name: "Add a PS4" })).toBeVisible();
  expect(await wider(page)).toBeLessThanOrEqual(0);
});

test("each PS4 says in words what it is doing, and one click switches on the same page", async ({ page }) => {
  await seedUpload(page, A);
  const { errors } = await start(page, [A, B, C]);
  await expect(now(page, A)).toHaveText("Uploading 37%");
  await expect(now(page, B)).toHaveText("In rest mode");
  await expect(now(page, C)).toHaveText("Connected · FW 11.00");
  // Three PS4s, three colours.
  const colours = await page.locator("[data-console-id]:visible .console-avatar").evaluateAll((els) => els.map((el) => (el as HTMLElement).style.getPropertyValue("--console")));
  expect(new Set(colours).size).toBe(3);
  await switcher(page, C).click();
  await expect(switcher(page, C)).toHaveAttribute("aria-current", "true");
  await expect(switcher(page, A)).not.toHaveAttribute("aria-current", "true");
  await expect(page).toHaveURL(/#\/faq$/);
  // The one on show opens its card.
  await switcher(page, C).click();
  await expect(page).toHaveURL(/#\/connection$/);
  await expect(page.locator(`[data-console-card="${C.addr}"]:visible`)).toBeInViewport();
  expect(errors).toEqual([]);
});

test("a row's whole width switches, also at its rim and with the wobble of a real click", async ({ page }) => {
  await start(page, [A, B]);
  const misses: string[] = [];
  // Middle, near each end, and the very edge.
  const spots = [[0.5, 0.5], [0.1, 0.5], [0.9, 0.5], [0.5, 0.06], [0.02, 0.5], [0.98, 0.5]];
  for (let i = 0; i < 12; i++) {
    const to = i % 2 === 0 ? B : A;
    const box = (await page.locator(`[data-console-tab="${to.addr}"]:visible`).boundingBox())!;
    const [fx, fy] = spots[i % spots.length];
    const wobble = [0, 2, 4, 7][i % 4];
    const x = box.x + box.width * fx;
    const y = box.y + box.height * fy;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x, y + wobble, { steps: 2 });
    await page.mouse.up();
    const picked = await expect(switcher(page, to)).toHaveAttribute("aria-current", "true", { timeout: 2000 }).then(() => true, () => false);
    if (!picked) misses.push(`click ${i} at ${fx},${fy} wobble ${wobble}`);
  }
  expect(misses).toEqual([]);
});

test("Alt and a number switches, and not while typing", async ({ page }) => {
  await start(page, [A, B, C]);
  await page.keyboard.press("Alt+3");
  await expect(switcher(page, C)).toHaveAttribute("aria-current", "true");
  await expect(page).toHaveURL(/#\/faq$/);
  await screen(page).getByRole("searchbox").first().press("Alt+1");
  await expect(switcher(page, C)).toHaveAttribute("aria-current", "true");
  // The list of shortcuts has it.
  await screen(page).getByRole("heading", { level: 1 }).click();
  await page.keyboard.press("?");
  await expect(page.getByRole("dialog").getByText("Switch to another PS4, in the order of the list")).toBeVisible();
});

test("moved from its menu with the keyboard, and the order and colours are kept", async ({ page }) => {
  await start(page, [A, B, C]);
  const colour = (c: Ps4) => switcher(page, c).locator(".console-avatar").evaluate((el) => (el as HTMLElement).style.getPropertyValue("--console"));
  const before = await Promise.all([A, B, C].map(colour));
  await options(page, A).focus();
  await page.keyboard.press("Enter");
  await expect(menu(page).getByRole("menuitem")).toHaveText(["Rename", "Move up", "Move down", "Add a PS4", "Manage PS4s", "Remove"]);
  await expect(menu(page).getByRole("menuitem", { name: "Move up" })).toBeDisabled();
  await expect(menu(page).getByRole("menuitem", { name: "Rename" })).toBeFocused();
  // The arrow skips Move up.
  await page.keyboard.press("ArrowDown");
  await expect(menu(page).getByRole("menuitem", { name: "Move down" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect.poll(() => shownAddrs(page)).toEqual([B.addr, A.addr, C.addr]);
  expect((await saved(page)).map((c) => c.addr)).toEqual([B.addr, A.addr, C.addr]);
  await expect(menu(page)).toHaveCount(0);
  await expect(options(page, A)).toBeFocused();
  await expect(switcher(page, A)).toHaveAttribute("aria-current", "true");
  expect(await Promise.all([A, B, C].map(colour))).toEqual(before);

  await page.keyboard.press("Enter");
  await expect(menu(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu(page)).toHaveCount(0);
  await expect(options(page, A)).toBeFocused();
  await page.reload();
  await expect.poll(() => shownAddrs(page)).toEqual([B.addr, A.addr, C.addr]);
});

test("dragged to a new place; a drag does not switch", async ({ page }) => {
  await start(page, [A, B, C]);
  const from = (await switcher(page, C).boundingBox())!;
  const to = (await switcher(page, A).boundingBox())!;
  const x = from.x + from.width / 2;
  await page.mouse.move(x, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(x, from.y - 4, { steps: 3 });
  await page.mouse.move(x, to.y + to.height / 2 - 4, { steps: 8 });
  await page.mouse.up();
  await expect.poll(() => shownAddrs(page)).toEqual([C.addr, A.addr, B.addr]);
  expect(await page.evaluate(() => String(window.getSelection() ?? ""))).toBe("");
  await expect(switcher(page, A)).toHaveAttribute("aria-current", "true");
  await switcher(page, B).click();
  await expect(switcher(page, B)).toHaveAttribute("aria-current", "true");
});

test("renamed in place: Enter saves, Escape keeps the old name, empty is the address", async ({ page }) => {
  await start(page, [A, B]);
  await options(page, A).click();
  await menu(page).getByRole("menuitem", { name: "Rename" }).click();
  const field = page.getByRole("textbox", { name: `New name for ${A.name}` });
  await expect(field).toBeFocused();
  await expect(field).toHaveValue(A.name!);
  // The field and its buttons fit the sidebar.
  const box = (await page.getByTestId("console-rename-editor").boundingBox())!;
  const side = (await page.getByTestId("desktop-sidebar").boundingBox())!;
  expect(box.x + box.width).toBeLessThanOrEqual(side.x + side.width);
  await field.fill("  Lounge  ");
  await page.keyboard.press("Enter");
  await expect(switcher(page, A)).toContainText("Lounge");
  await expect(switcher(page, A)).toBeFocused();
  expect((await saved(page)).map((c) => c.name)).toEqual(["Lounge", "Office"]);

  await switcher(page, B).click({ button: "right" });
  await menu(page).getByRole("menuitem", { name: "Rename" }).click();
  await page.getByRole("textbox", { name: "New name for Office" }).fill("Not this");
  await page.keyboard.press("Escape");
  await expect(switcher(page, B)).toContainText("Office");

  await switcher(page, B).click({ button: "right" });
  await menu(page).getByRole("menuitem", { name: "Rename" }).click();
  await page.getByRole("textbox", { name: "New name for Office" }).fill("  ");
  await page.getByTestId("console-rename-editor").getByRole("button", { name: "Save name" }).click();
  await expect(switcher(page, B)).toContainText(`PS4 (${B.addr})`);
  // It was never switched to.
  await expect(switcher(page, A)).toHaveAttribute("aria-current", "true");
});

test("removed only after the question, also one that is not on show", async ({ page }) => {
  await start(page, [A, B, C]);
  await switcher(page, C).click({ button: "right" });
  await menu(page).getByRole("menuitem", { name: "Remove" }).click();
  const question = page.getByRole("alertdialog", { name: 'Remove "Bedroom"?' });
  await expect(question).toBeVisible();
  await question.getByRole("button", { name: "Cancel" }).click();
  expect(await shownAddrs(page)).toEqual([A.addr, B.addr, C.addr]);
  await switcher(page, C).click({ button: "right" });
  await menu(page).getByRole("menuitem", { name: "Remove" }).click();
  await question.getByRole("button", { name: "Remove" }).click();
  await expect.poll(() => shownAddrs(page)).toEqual([A.addr, B.addr]);
  await expect(switcher(page, A)).toHaveAttribute("aria-current", "true");
});

test("Manage PS4s: order, name, and each one's card", async ({ page }) => {
  await start(page, [A, B, C]);
  await options(page, A).click();
  await menu(page).getByRole("menuitem", { name: "Manage PS4s" }).click();
  const dialog = page.getByRole("dialog", { name: "Manage PS4s" });
  await dialog.getByRole("button", { name: "Move Bedroom up" }).click();
  await expect(dialog.getByTestId("roster-name")).toHaveText(["Living room", "Bedroom", "Office"]);
  await dialog.getByRole("button", { name: "Rename Office" }).click();
  await dialog.getByRole("textbox", { name: "New name for Office" }).fill("Study");
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("button", { name: "Rename Study" })).toBeFocused();
  await expect(dialog.getByTestId("roster-name")).toHaveText(["Living room", "Bedroom", "Study"]);
  await dialog.getByRole("button", { name: "Remove: Bedroom" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove" }).click();
  await expect(dialog.getByTestId("roster-name")).toHaveText(["Living room", "Study"]);
  await dialog.getByRole("button", { name: "Open: Study" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator(`[data-console-card="${B.addr}"]:visible`)).toBeInViewport();
});

test("each PS4 keeps its own screens: what is typed for one is there when it comes back", async ({ page }) => {
  await start(page, [A, B]);
  const search = screen(page).getByRole("searchbox").first();
  await search.fill("rest mode");
  await switcher(page, B).click();
  await expect(search).toHaveValue("");
  await search.fill("firewall");
  await expect(screen(page)).toHaveCount(1);
  await switcher(page, A).click();
  await expect(search).toHaveValue("rest mode");
  await switcher(page, B).click();
  await expect(search).toHaveValue("firewall");
});

test("one PS4's folder does not come along; the other's own does", async ({ page }) => {
  const dirs: string[] = [];
  await seedConsoles(page, [A, C]);
  await mockConsoles(page, (path, req) => {
    if (path !== "/api/ps4/fs/list") return undefined;
    const q = new URL(req.url()).searchParams;
    dirs.push(`${q.get("addr")} ${q.get("path")}`);
    return { body: { path: q.get("path"), entries: [{ name: "x.pkg", kind: "file", size: 5, mtime: 1765000000 }], more: false } };
  });
  await openScreen(page, "/files?path=%2Fdata%2Fonly-here", "Files");
  await expect.poll(() => dirs).toContain(`${A.addr} /data/only-here`);
  await switcher(page, C).click();
  await expect(page).toHaveURL(/#\/files/);
  await expect.poll(() => dirs.some((d) => d.startsWith(C.addr))).toBe(true);
  expect(dirs).not.toContain(`${C.addr} /data/only-here`);
  dirs.length = 0;
  await switcher(page, A).click();
  await expect.poll(() => dirs).toContain(`${A.addr} /data/only-here`);
});

test("what an address asked of one PS4 never reaches the other's screens, not even for a moment", async ({ page }) => {
  await start(page, [A, C], "/files?view=search&title=CUSA00001", "Files");
  const pattern = screen(page).locator("input[value]").filter({ visible: true });
  const values = () => pattern.evaluateAll((els) => els.map((el) => (el as HTMLInputElement).value));
  await expect.poll(values).toContain("*CUSA00001*");
  await switcher(page, C).click();
  await expect(page).toHaveURL(/#\/files\?view=search$/);
  await expect(switcher(page, C)).toHaveAttribute("aria-current", "true");
  expect(await values()).not.toContain("*CUSA00001*");
});

test("Settings brings back the page last used with that PS4", async ({ page }) => {
  await start(page, [A, B]);
  await switcher(page, B).click();
  await page.goto("/#/settings");
  await screen(page).getByTestId("console-switch-mode").selectOption({ label: "Open the page I last used there" });
  await switcher(page, A).click();
  await expect(page).toHaveURL(/#\/faq$/);
  await switcher(page, B).click();
  await expect(page).toHaveURL(/#\/settings$/);
});

test("with one PS4 Settings says nothing about switching", async ({ page }) => {
  await start(page, [A], "/settings", "Settings");
  await expect(page.getByTestId("console-switch-mode")).toHaveCount(0);
});

test("folded, the sidebar has the badges, with names for a screen reader", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("ps4upload.sidebar.collapsed.v1", "1"));
  await start(page, [A, B, C]);
  await expect(page.getByRole("button", { name: "Living room, Connected · FW 9.00" })).toHaveAttribute("aria-current", "true");
  await page.getByRole("button", { name: "Switch to Office, In rest mode" }).click();
  await expect(switcher(page, B)).toHaveAttribute("aria-current", "true");
  await shot(page, "desktop-1280-folded");
});

for (const [n, list] of [[1, [A]], [3, [A, B, C]], [8, EIGHT]] as const) {
  test(`${n} PS4${n > 1 ? "s" : ""} on a computer and a phone`, async ({ page }) => {
    await seedUpload(page, A);
    await page.setViewportSize({ width: 1280, height: 800 });
    await start(page, [...list], "/home", "Home");
    await expect(now(page, A)).toHaveText("Uploading 37%");
    // The screens' list keeps most of the sidebar.
    const nav = (await page.getByTestId("desktop-sidebar").getByRole("navigation").boundingBox())!;
    expect(nav.height).toBeGreaterThan(290);
    await shot(page, `desktop-1280-${n}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(page.getByTestId("console-switcher-bar")).toBeVisible();
    await expect(page.locator("[data-top-bar] [data-console-id]:visible")).toHaveCount(1);
    expect(await wider(page)).toBeLessThanOrEqual(0);
    await shot(page, `phone-390-${n}`);
    await page.getByTestId("roster-picker-trigger").click();
    await expect(page.locator("[data-sheet-console]")).toHaveCount(n);
    expect(await wider(page)).toBeLessThanOrEqual(0);
    await shot(page, `phone-390-${n}-list`);
  });
}

for (const [look, theme, lang, contrast] of [
  ["light", "light", "en", "normal"],
  ["dark", "dark", "en", "normal"],
  ["contrast", "dark", "en", "high"],
  ["arabic", "light", "ar", "normal"],
] as const) {
  test(`the list and its menu, ${look}`, async ({ page }) => {
    await page.addInitScript(
      ([t, l, c]) => {
        localStorage.setItem("ps4upload.settings.v1", JSON.stringify({ theme: t }));
        localStorage.setItem("ps4upload.lang", l);
        if (c === "high") document.documentElement.dataset.contrast = "high";
      },
      [theme, lang, contrast] as const,
    );
    await page.setViewportSize({ width: 1280, height: 800 });
    await seedUpload(page, A);
    await seedConsoles(page, EIGHT);
    await mockConsoles(page);
    await page.goto("/#/faq");
    await expect(now(page, A)).toContainText("37%");
    if (contrast === "high") await page.evaluate(() => (document.documentElement.dataset.contrast = "high"));
    await page.locator(`[data-console-menu="${A.addr}"]:visible`).click();
    await expect(menu(page)).toBeVisible();
    // Whole inside the window.
    const box = (await menu(page).boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(1280);
    expect(box.y + box.height).toBeLessThanOrEqual(800);
    await shot(page, `look-${look}`);
  });
}

test.describe("a tablet", () => {
  test.use({ viewport: { width: 1024, height: 768 }, hasTouch: true, isMobile: true });

  test("a long press on another PS4 opens its menu and does not switch", async ({ page }) => {
    await start(page, [A, B]);
    const box = (await switcher(page, B).boundingBox())!;
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: box.x + 60, y: box.y + box.height / 2 }] });
    await expect(menu(page)).toBeVisible();
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    // Letting go neither closes it nor switches.
    await page.waitForTimeout(400);
    await expect(menu(page)).toBeVisible();
    await expect(switcher(page, A)).toHaveAttribute("aria-current", "true");
    await menu(page).getByRole("menuitem", { name: "Move up" }).tap();
    await expect.poll(() => shownAddrs(page)).toEqual([B.addr, A.addr]);
    await switcher(page, B).tap();
    await expect(switcher(page, B)).toHaveAttribute("aria-current", "true");
  });
});

test("a system contrast theme still frames the PS4 on show", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await start(page, [A, B]);
  const outline = (c: Ps4) => page.locator(`[data-console-tab="${c.addr}"]:visible`).evaluate((el) => getComputedStyle(el).outlineStyle);
  expect(await outline(A)).toBe("solid");
  expect(await outline(B)).toBe("none");
  await shot(page, "look-forced-colors");
});

test.describe("phone", () => {
  test.use({ viewport: { width: 360, height: 800 }, hasTouch: true, isMobile: true });

  test("a wide phone has room for two badges", async ({ page }) => {
    await page.setViewportSize({ width: 430, height: 932 });
    await seedUpload(page, A);
    await start(page, [A, B, C]);
    expect(await shownAddrs(page)).toEqual([A.addr, B.addr, C.addr]);
    // Not at the cost of how far the upload is.
    await expect(now(page, A)).toHaveText("Uploading 37%");
    expect(await now(page, A).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    await shot(page, "phone-430-3");
  });

  test("a tap on the other PS4's badge switches; the name opens the list", async ({ page }) => {
    const { errors } = await start(page, [A, B]);
    expect(await wider(page)).toBeLessThanOrEqual(0);
    const box = (await switcher(page, B).boundingBox())!;
    expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(44);
    await switcher(page, B).tap();
    await expect(switcher(page, B)).toHaveAttribute("aria-current", "true");
    await expect(page).toHaveURL(/#\/faq$/);
    await page.getByTestId("roster-picker-trigger").tap();
    const sheet = page.getByRole("dialog", { name: "Your PS4s" });
    await expect(sheet.locator("[data-sheet-console]")).toHaveCount(2);
    await sheet.locator(`[data-sheet-console="${A.addr}"]`).tap();
    await expect(sheet).toHaveCount(0);
    await expect(switcher(page, A)).toHaveAttribute("aria-current", "true");
    await page.getByTestId("roster-picker-trigger").tap();
    await sheet.getByRole("button", { name: "Add a PS4" }).tap();
    await expect(page.getByRole("textbox", { name: "PS4 IP address" })).toBeFocused();
    expect(errors).toEqual([]);
  });

  for (const lang of ["en", "de", "ru", "ar"]) {
    test(`three PS4s and Manage PS4s fit a narrow phone (${lang})`, async ({ page }) => {
      await page.addInitScript((l) => localStorage.setItem("ps4upload.lang", l), lang);
      await seedConsoles(page, [EIGHT[5], B, C]);
      await mockConsoles(page);
      await page.goto("/#/files");
      await expect(page.getByTestId("console-switcher-bar")).toBeVisible();
      expect(await wider(page)).toBeLessThanOrEqual(0);
      await page.getByTestId("roster-picker-trigger").tap();
      await expect(page.locator("[data-sheet-console]")).toHaveCount(3);
      await page.locator("[data-testid=roster-manage]:visible").tap();
      const list = page.getByTestId("roster-manage-modal");
      await expect(list.locator("[data-manage-console]")).toHaveCount(3);
      await shot(page, `phone-360-manage-${lang}`);
      await list.getByTestId("roster-rename").nth(1).tap();
      const box = (await page.getByTestId("roster-rename-editor").boundingBox())!;
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(360);
      expect(await wider(page)).toBeLessThanOrEqual(0);
    });
  }
});
