// Hiding Play and Rooms, and the order of the pinned screens. No console is contacted.
import { expect, test, type Page } from "@playwright/test";
import { mockEngine, seedConsole } from "./fixtures/engine";

const SETTINGS = "ps4upload.settings.v1";

async function open(page: Page, saved: { hiddenNav?: string[]; pinnedNav?: string[] }) {
  await seedConsole(page);
  await page.addInitScript(
    ([key, value]) => {
      // Only the first load: a reload must find what the app saved.
      if (sessionStorage.getItem("seeded")) return;
      sessionStorage.setItem("seeded", "1");
      localStorage.setItem(key, value);
    },
    [SETTINGS, JSON.stringify(saved)] as const,
  );
  await mockEngine(page);
  await page.goto("/#/more");
  await expect(page.locator("main li > a").first()).toBeVisible();
}

const hrefs = (page: Page, selector: string) =>
  page.locator(selector).evaluateAll((all) => all.map((a) => a.getAttribute("href")!.replace(/^#/, "")));
const links = (page: Page) => hrefs(page, '[data-testid="sidebar-link"]');
const pins = (page: Page, group = "nav-pinned") => hrefs(page, `[data-testid="${group}"] li > a`);
const ROOMS = "/play?mode=rooms";

test.describe("the sidebar at 1280 px", () => {
  test.use({ viewport: { width: 1280, height: 900 } });

  test("saved choices are kept, and Bug Report and Thanks sit below Pinned", async ({ page }) => {
    await open(page, { hiddenNav: ["/cheats"], pinnedNav: ["/files", "/saves"] });
    expect((await links(page)).slice(0, 7)).toEqual(["/home", "/play", ROOMS, "/files", "/saves", "/bug-report", "/thanks"]);
    expect(await links(page)).not.toContain("/cheats");
  });

  test("a Play or Go live hidden by an older version does not hide Play", async ({ page }) => {
    await open(page, { hiddenNav: ["/cheats", "/play", "/go-live"] });
    expect(await links(page)).toContain("/play");
    expect(await links(page)).not.toContain("/cheats");
  });

  test("Play and Rooms hide, stay in More, and come back from there", async ({ page }) => {
    await open(page, {});
    const side = page.getByTestId("desktop-sidebar");
    for (const name of ["Play", "Rooms"]) {
      await side.getByRole("link", { name, exact: true }).hover();
      await side.getByRole("button", { name: `Hide ${name} from the sidebar` }).click();
    }
    expect(await links(page)).not.toContain("/play");
    await expect(side.getByText("2 hidden")).toBeVisible();
    await page.reload();
    const show = page.locator("main").getByRole("button", { name: "Show Play in the sidebar" });
    await expect(show).toBeVisible();
    expect(await links(page)).not.toContain("/play");
    expect(await links(page)).not.toContain(ROOMS);
    await show.click();
    expect((await links(page)).slice(0, 2)).toEqual(["/home", "/play"]);
  });

  test("Edit moves the pins with the arrows, by keyboard", async ({ page }) => {
    await open(page, { pinnedNav: ["/files", "/saves", "/play"] });
    const group = page.getByTestId("nav-pinned");
    const before = (await group.locator('a[href$="/files"]').boundingBox())!.height;
    await group.getByRole("button", { name: "Edit" }).focus();
    await page.keyboard.press("Enter");
    expect((await group.locator('a[href$="/files"]').boundingBox())!.height).toBeCloseTo(before, 0);
    await group.getByRole("button", { name: "Move Play up" }).focus();
    await page.keyboard.press("Enter");
    await expect.poll(() => pins(page)).toEqual(["/files", "/play", "/saves"]);
    // The focus went with the row: the same key moves it on.
    await expect(group.getByRole("button", { name: "Move Play up" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect.poll(() => pins(page)).toEqual(["/play", "/files", "/saves"]);
    await expect(group.getByRole("button", { name: "Move Play down" })).toBeFocused();
    await group.getByRole("button", { name: "Done" }).click();
    await expect(group.getByRole("button", { name: /^Move/ })).toHaveCount(0);
    await page.reload();
    await expect.poll(() => pins(page)).toEqual(["/play", "/files", "/saves"]);
  });
});

test.describe("a tablet, by touch", () => {
  test.use({ viewport: { width: 1100, height: 800 }, isMobile: true, hasTouch: true });

  test("the arrows are large enough for a finger", async ({ page }) => {
    await open(page, { pinnedNav: ["/files", "/captures"] });
    const group = page.getByTestId("nav-pinned");
    await group.getByRole("button", { name: "Edit" }).tap();
    const down = group.getByRole("button", { name: "Move Files down" });
    const box = (await down.boundingBox())!;
    expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(44);
    await down.tap();
    await expect.poll(() => pins(page)).toEqual(["/captures", "/files"]);
  });
});

test.describe("More on a 320 px phone", () => {
  test.use({ viewport: { width: 320, height: 640 }, isMobile: true, hasTouch: true });

  test("Play and Rooms are listed, Pinned is above Bug Report, arrows reorder", async ({ page }) => {
    await open(page, { hiddenNav: ["/play#hidden"], pinnedNav: ["/files", "/captures"] });
    const main = page.locator("main");
    await expect(main.getByRole("link", { name: "Play", exact: true })).toBeVisible();
    await expect(main.getByRole("link", { name: "Rooms", exact: true })).toBeVisible();
    const pinned = (await page.getByTestId("more-pinned").boundingBox())!;
    const report = (await main.getByRole("link", { name: "Bug Report", exact: true }).boundingBox())!;
    expect(report.y).toBeGreaterThan(pinned.y + pinned.height - 1);
    await page.getByTestId("more-pinned").getByRole("button", { name: "Edit" }).tap();
    await page.getByRole("button", { name: "Move Files down" }).tap();
    await expect.poll(() => pins(page, "more-pinned")).toEqual(["/captures", "/files"]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  });
});
