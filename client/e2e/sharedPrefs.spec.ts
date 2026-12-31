// Two browsers of one engine (the web UI): the sidebar arranged in one is arranged so in the
// other, and a controller alone gets around TV mode. No engine runs and no console is contacted.
import { expect, test } from "@playwright/test";
import { bodyOf, mockEngine, seedConsole, watchErrors } from "./fixtures/engine";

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
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await page.addInitScript(() => {
    localStorage.setItem("ps4upload.tv_mode.v1", "on");
    const held = new Set<number>();
    const w = window as unknown as { tap: (i: number) => number; reads: number };
    w.reads = 0;
    w.tap = (i) => {
      held.add(i);
      return w.reads;
    };
    navigator.getGamepads = () => {
      w.reads++;
      const pads = [{ id: "Wireless Controller (STANDARD GAMEPAD)", index: 0, mapping: "standard", connected: true, axes: [0, 0], buttons: Array.from({ length: 17 }, (_, i) => ({ pressed: held.has(i) })) }] as unknown as (Gamepad | null)[];
      // Held for one look of the app and no longer: a direction held for 0.4 s repeats, which a busy
      // computer reached between a press and its release from the test.
      held.clear();
      return pads;
    };
  });
  await mockEngine(page, (path) => (path === "/api/ps4/rp/status" ? { body: { registered: true, nickname: "x", session: "idle" } } : undefined));
  await page.goto("/");
  await expect(page.getByTestId("tv-play")).toBeFocused();
  // For as long as the app needs to see it and that it was let go, however busy the computer is.
  const seen = async (from: number) => {
    await page.waitForFunction((n) => (window as unknown as { reads: number }).reads >= n + 4, from);
    await page.waitForTimeout(60);
  };
  const press = async (i: number) => seen(await page.evaluate((b) => (window as unknown as { tap: (i: number) => number }).tap(b), i));
  // What is held at the app's first look at the controller is no press: let it look first.
  await seen(0);
  // Right to Play settings: Cross opens them, Circle closes them and the focus comes back.
  await press(15);
  await expect(page.getByTestId("tv-settings-open")).toBeFocused();
  await press(0);
  await expect(page.getByTestId("tv-settings")).toBeVisible();
  await press(1);
  await expect(page.getByTestId("tv-settings")).toHaveCount(0);
  await expect(page.getByTestId("tv-settings-open")).toBeFocused();
  // Down to Join a Play Room: a screen of its own, and back.
  await press(13);
  await expect(page.getByTestId("tv-join-go")).toBeFocused();
  await press(0);
  await expect(page.getByTestId("tv-home")).toBeHidden();
  await press(1);
  await expect(page.getByTestId("tv-home")).toBeVisible();
  expect(errors).toEqual([]);
});
