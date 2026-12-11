// Two browsers of one engine (the web UI): the sidebar arranged in one is arranged so in the
// other, and a controller alone gets around TV mode. No engine runs and no console is contacted.
import { expect, test } from "@playwright/test";
import { bodyOf, mockEngine, seedConsole } from "./fixtures/engine";

test("a screen pinned in one browser is pinned in the next", async ({ browser }) => {
  let doc: { rev: number; keys: unknown } = { rev: 0, keys: {} };
  const open = async () => {
    const page = await (await browser.newContext()).newPage();
    await seedConsole(page);
    await mockEngine(page, (path, req) => {
      if (path !== "/api/shared/prefs") return undefined;
      if (req.method() === "GET") return { body: doc };
      const b = bodyOf(req);
      if (b.base_rev !== doc.rev) return { status: 409, body: { error: "changed", reason: "changed" } };
      doc = { rev: doc.rev + 1, keys: b.keys };
      return { body: { rev: doc.rev } };
    });
    await page.goto("/#/home");
    await expect(page.getByRole("heading", { level: 1, name: "Home", exact: true })).toBeVisible();
    return page;
  };
  const one = await open();
  const row = one.getByTestId("desktop-sidebar").getByRole("listitem").filter({ hasText: "Cheats" });
  await row.hover();
  await row.getByRole("button", { name: "Pin Cheats" }).click();
  await expect(one.getByTestId("nav-pinned")).toContainText("Cheats");
  await expect.poll(() => JSON.stringify(doc)).toContain("/cheats");
  const two = await open();
  await expect(two.getByTestId("nav-pinned")).toContainText("Cheats");
});

test("TV mode's menus work with only a controller", async ({ page }) => {
  await seedConsole(page);
  await page.addInitScript(() => {
    localStorage.setItem("ps4upload.tv_mode.v1", "on");
    const held = new Set<number>();
    const w = window as unknown as { hold: (i: number) => void; release: () => void };
    w.hold = (i) => void held.add(i);
    w.release = () => held.clear();
    navigator.getGamepads = () =>
      [{ connected: true, axes: [0, 0], buttons: Array.from({ length: 17 }, (_, i) => ({ pressed: held.has(i) })) }] as unknown as (Gamepad | null)[];
  });
  await mockEngine(page, (path) => (path === "/api/ps4/rp/status" ? { body: { registered: true, nickname: "x", session: "idle" } } : undefined));
  await page.goto("/");
  await expect(page.getByTestId("tv-play")).toBeFocused();
  const press = async (i: number) => {
    await page.evaluate((b) => (window as unknown as { hold: (i: number) => void }).hold(b), i);
    await page.waitForTimeout(120);
    await page.evaluate(() => (window as unknown as { release: () => void }).release());
    await page.waitForTimeout(120);
  };
  await press(13);
  await expect(page.getByTestId("tv-go-install")).toBeFocused();
  // A screen of the full app, and back.
  await press(0);
  await expect(page.getByRole("heading", { level: 1, name: "Upload & Install", exact: true })).toBeVisible();
  await press(1);
  await expect(page.getByTestId("tv-home")).toBeVisible();
});
