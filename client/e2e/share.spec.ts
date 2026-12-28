// Share, both sides, against the made-up engine: from Saves, Captures, Cheats, and a friend's
// link. No engine runs, and no PS4, hub or friend is contacted.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";

const LINK = "https://ps4upload.phantomptr.com/share/#room=AbCdEfGhIjKlMnOpQrStUv&fp=AA&hub=h";
const ID = "CUSA00001";

const made = (requests: unknown[] = []) => ({
  id: "s1",
  state: "open",
  title: "Game One",
  expires_in_s: 86_340,
  url: LINK,
  lan_url: null,
  works: "anywhere",
  items: [],
  requests,
});

const rx = (state: string, extra: Record<string, unknown> = {}) => ({
  id: "r1",
  state,
  from: "Sam",
  title: "Game One",
  title_id: ID,
  items: [
    { id: "i1", kind: "save", name: "Game One save", title_id: ID, size: 1_200_000, files: 2 },
    { id: "i2", kind: "cheats", name: "Game One cheats", title_id: ID, size: 4000, files: 1 },
  ],
  accepted: [],
  bytes_done: 0,
  bytes_total: 0,
  error: null,
  path: null,
  dest: null,
  received: [],
  ...extra,
});

/** A PS4 with a game's saves (two users), captures and cheats. `state` is what the engine says. */
async function setup(page: Page) {
  const state = { share: made(), shares: [] as unknown[], rx: rx("offered") as unknown };
  const posts: [string, unknown][] = [];
  await seedConsole(page);
  await mockEngine(page, (path, req): Answer | undefined => {
    if (req.method() === "POST" && path.startsWith("/api/share")) posts.push([path, bodyOf(req)]);
    const save = (user: string) => ({ user, title_id: ID, size: 3_145_824, saves: [{ name: "SAVE0", size: 3_145_824, complete: true }] });
    if (path === "/api/ps4/saves") return { body: { titles: [save("10000001"), save("10000002")] } };
    if (path === "/api/ps4/users") {
      const user = (slot: number, name: string) => ({ slot, user_id: 0x10000000 + slot, name, state: { account_id: slot === 1 ? "00000000000000aa" : null }, activated: slot === 1 });
      return { body: { users: [user(1, "Ann"), user(2, "Ben")] } };
    }
    if (path === "/api/ps4/games") return { body: { games: [{ title_id: ID, name: "Game One", version: "01.00" }] } };
    if (path === "/api/ps4/captures") {
      const c = (n: number) => ({ path: `/user/av_contents/photo/Game One/${n}.jpg`, name: `${n}.jpg`, kind: "photo", game: "Game One", size: 2048, mtime: n, location: "internal", deletable: true });
      return { body: { items: [c(1), c(2)], truncated: false } };
    }
    if (path === "/api/ps4/cheats") {
      return { body: { goldhen: true, games: [{ title_id: ID, name: "Game One", version: "01.00", patch: false, cheats: [{ file: `${ID}_01.00.json`, format: "json", version: "01.00", matches: true }] }] } };
    }
    if (path === "/api/share" && req.method() === "GET") return { body: { shares: state.shares, receives: [], history: [] } };
    if (path === "/api/share" || path.startsWith("/api/share/s1")) return { body: state.share };
    if (path === "/api/share/receive") return { body: { id: "r1" } };
    if (path.endsWith("/use-save")) return { body: { ok: true, transfers: ["t1"] } };
    // null: the engine was restarted and knows no receive any more.
    if (path === "/api/share/receive/r1") return state.rx ? { body: state.rx } : { status: 404, body: { error: "no such receive" } };
    if (path.startsWith("/api/share/receive/r1")) return { body: { ok: true } };
    return undefined;
  });
  return { state, posts };
}

/** Nothing wider than the window, and the button inside its panel. */
async function fits(page: Page, panel: Locator, button: Locator) {
  const p = (await panel.boundingBox())!;
  const b = (await button.boundingBox())!;
  expect(b.x).toBeGreaterThanOrEqual(p.x);
  expect(b.x + b.width).toBeLessThanOrEqual(p.x + p.width);
  expect(b.y + b.height).toBeLessThanOrEqual(p.y + p.height + 1);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
}

for (const width of [1280, 390]) {
  test(`a save is shared from Saves, and a friend who asks is allowed (${width}px)`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await page.setViewportSize({ width, height: 900 });
    const { state, posts } = await setup(page);
    await openScreen(page, "/saves", "Save Data");
    await page.getByTestId("save-share").click();
    const dialog = page.getByRole("dialog");
    await expect(page.getByTestId("share-save")).toHaveAttribute("data-state", "on");
    await expect(page.getByTestId("share-media")).toHaveAttribute("data-state", "off");
    await expect(page.getByTestId("share-save-slot")).toHaveCount(2);
    await page.getByTestId("share-media").getByRole("checkbox").click();
    await page.getByRole("radio", { name: "Anyone with the link" }).click();
    await page.getByTestId("share-note").fill("Try the second level!");
    await fits(page, dialog, page.getByTestId("share-go"));
    state.share = made([
      { request: 1, name: "Alex", wants: ["i1"], wants_names: ["Game One save"], state: "asking", bytes_done: 0, bytes_total: 0, why: null },
    ]);
    await page.getByTestId("share-go").click();
    await expect(page.getByTestId("share-qr")).toBeVisible();
    await expect(page.getByTestId("share-url")).toHaveText(LINK);
    await fits(page, dialog, page.getByTestId("share-done"));
    await page.getByTestId("share-allow").click();
    await expect.poll(() => posts.length).toBe(2);
    expect(posts[0]).toEqual([
      "/api/share",
      expect.objectContaining({
        title_id: ID,
        one_use: false,
        items: [
          { kind: "save", console: "192.0.2.10", user: "10000001" },
          { kind: "media", console: "192.0.2.10", paths: ["/user/av_contents/photo/Game One/1.jpg", "/user/av_contents/photo/Game One/2.jpg"] },
          { kind: "note", text: "Try the second level!" },
        ],
      }),
    ]);
    expect(posts[1]).toEqual(["/api/share/s1/decide", { request: 1, allow: true }]);
    expect(errors).toEqual([]);
  });
}

test("captures and cheats are shared from their own screens", async ({ page }) => {
  const { posts } = await setup(page);
  await openScreen(page, "/captures", "Screenshots & Clips");
  await expect(page.getByTestId("captures-share")).toBeDisabled();
  await page.getByRole("button", { name: "Pick 2.jpg" }).or(page.locator('button[aria-pressed="false"]').filter({ has: page.locator("svg.lucide-square") })).first().click();
  await page.getByTestId("captures-share").click();
  await expect(page.getByTestId("share-media")).toHaveAttribute("data-state", "on");
  await expect(page.getByTestId("share-save")).toHaveCount(0);
  await page.getByTestId("share-go").click();
  await expect(page.getByTestId("share-made")).toBeVisible();
  await page.getByTestId("share-done").click();
  await openScreen(page, "/cheats", "Cheats");
  await page.getByTestId("cheats-share").click();
  await expect(page.getByTestId("share-cheats")).toHaveAttribute("data-state", "on");
  await page.getByTestId("share-go").click();
  await expect(page.getByTestId("share-made")).toBeVisible();
  const items = posts.map(([, b]) => (b as { items: unknown[] }).items);
  expect(items[0]).toEqual([expect.objectContaining({ kind: "media" })]);
  expect(items[1]).toEqual([{ kind: "cheats", console: "192.0.2.10", paths: [`${ID}_01.00.json`] }]);
});

test("a friend's link: nothing arrives before Accept, nothing reaches the PS4 before a yes", async ({ page }) => {
  const { errors } = watchErrors(page);
  const { state, posts } = await setup(page);
  await openScreen(page, `/share?receive=${encodeURIComponent(LINK)}`, "Share");
  await expect(page.getByTestId("receive-link")).toHaveValue(LINK);
  expect(posts).toEqual([]);
  await page.getByTestId("receive-open").click();
  await expect(page.getByTestId("receive-offer")).toContainText("Sam shared Game One");
  await page.getByTestId("receive-item").nth(1).getByRole("checkbox").click();
  await page.getByTestId("receive-accept").click();
  await expect(page.getByTestId("receive-progress-text")).toContainText("Waiting for Sam");
  expect(posts.at(-1)).toEqual(["/api/share/receive/r1/accept", { items: ["i1"] }]);
  state.rx = rx("done", { accepted: ["i1"], dest: "/tmp/in", received: [{ item: "i1", path: "/tmp/in/Game One save" }] });
  await expect(page.getByTestId("receive-done")).toBeVisible({ timeout: 10_000 });
  // The save: for the user picked, and only after the question.
  await expect(page.getByTestId("receive-save-user")).toHaveValue("10000001");
  await expect(page.getByTestId("save-not-activated")).toHaveCount(0);
  await page.getByTestId("receive-save-user").selectOption("10000002");
  // Ben was never activated: said before anything is sent.
  await expect(page.getByTestId("save-not-activated")).toContainText("Ben · This user isn't activated");
  await page.getByTestId("receive-use-save").click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("backed up on this computer first");
  // Which game it goes into, whatever the friend called it.
  await expect(ask).toContainText(ID);
  expect(posts).toHaveLength(2);
  await ask.getByRole("button", { name: "Use this save" }).click();
  await expect(page.getByTestId("received-result")).toContainText("On its way to the PS4");
  expect(posts.at(-1)).toEqual(["/api/share/receive/r1/use-save", { addr: "192.0.2.10", user: "10000002", item: "i1" }]);
  expect(errors).toEqual([]);
});

test("a friend who asks after the panel was closed is answered on the Share screen", async ({ page }) => {
  const { state, posts } = await setup(page);
  state.share = made([
    { request: 4, name: "Alex", wants: ["i1"], wants_names: ["Game One save"], state: "asking", bytes_done: 0, bytes_total: 0, why: null },
  ]);
  state.shares = [state.share];
  await openScreen(page, "/share", "Share");
  await expect(page.getByTestId("open-shares")).toContainText("Alex asks for");
  await page.getByTestId("share-decline").click();
  await expect.poll(() => posts.at(-1)).toEqual(["/api/share/s1/decide", { request: 4, allow: false }]);
});

test("a receive the engine no longer knows goes back to the form and says why", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 404/);
  const { state } = await setup(page);
  await openScreen(page, `/share?receive=${encodeURIComponent(LINK)}`, "Share");
  await page.getByTestId("receive-open").click();
  await expect(page.getByTestId("receive-offer")).toContainText("Sam shared Game One");
  state.rx = null;
  await expect(page.getByTestId("receive-error")).toHaveText("This receive is no longer running: the app's engine was restarted. Open the link again.");
  // The form is back, ready to open the link again.
  await expect(page.getByTestId("receive-open")).toBeVisible();
  await expect(page.getByTestId("receive-offer")).toHaveCount(0);
  expect(errors).toEqual([]);
});
