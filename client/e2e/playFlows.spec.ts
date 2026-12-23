// Play's own dead ends, against the made-up engine: a stream asked for on Home with another tab open
// last, a pairing or a picture size the PS4 refuses. No engine runs and no console is contacted.
import { expect, test, type Page } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

/** A paired PS4: each start is written down and answered with a stream, or refused with `refuse`. */
async function paired(page: Page, o: { refuse?: { code: string; error: string } } = {}) {
  const starts: Record<string, unknown>[] = [];
  const rooms: string[] = [];
  let status: Record<string, unknown> = { registered: true, nickname: "PS4-123", session: "idle", users: [{ id: "0a1b2c3d", name: "Sam", chosen: true }] };
  await mockEngine(page, (path, req) => {
    if (/\/join\/(open|invite)/.test(path)) rooms.push(path);
    if (path === "/api/ps4/rp/status") return { body: status };
    if (path === "/api/ps4/rp/start") {
      starts.push(bodyOf(req));
      status = { ...status, session: "streaming", session_id: starts.length };
      return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    }
    return undefined;
  });
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    if (!o.refuse) return ws.send(JSON.stringify({ stage: "streaming" }));
    status = { ...status, session: "idle", ...o.refuse };
    ws.send(JSON.stringify({ stage: "idle", error: o.refuse.error }));
    void ws.close();
  });
  return { starts, rooms };
}

for (const lastTab of ["mine", "device", "together"])
  test(`Play on Home starts the stream on its own tab (last tab: ${lastTab})`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await seedConsole(page);
    await page.addInitScript((tab) => window.localStorage.setItem("ps4upload.play.tab", tab), lastTab);
    const { starts, rooms } = await paired(page);
    await openScreen(page, "/home", "Home");
    await page.getByTestId("home-play-start").click();
    await expect.poll(() => starts.length).toBe(1);
    await expect(page.getByRole("radio", { name: "Play here" })).toBeChecked();
    await expect(page.getByTestId("rp-stop")).toBeVisible();
    await expect(page.getByTestId("play-room-here")).toHaveCount(0);
    expect(rooms).toEqual([]);
    expect(errors).toEqual([]);
  });

test("a pairing the PS4 refuses: Pair again opens the pair step, and Home asks for it too", async ({ page }) => {
  await seedConsole(page);
  await paired(page, { refuse: { code: "keys", error: "refused" } });
  await openScreen(page, "/play", "Play");
  await page.getByTestId("rp-start").click();
  await page.getByTestId("rp-err-pair-again").click();
  await expect(page.locator('[data-step="pair"]')).toHaveAttribute("data-state", "todo");
  await expect(page.getByTestId("play-setup-pair-stale")).toBeVisible();
  await expect(page.getByText("Play is ready")).toHaveCount(0);
  await openScreen(page, "/home", "Home");
  await expect(page.getByTestId("home-play")).toHaveAttribute("data-state", "setup");
});

test("a refused picture size offers 720p in one press, for that stream only", async ({ page }) => {
  await seedConsole(page);
  const { starts } = await paired(page, { refuse: { code: "video_refused", error: "Nagare: AvCap" } });
  await openScreen(page, "/play", "Play");
  await page.getByLabel("Picture", { exact: true }).selectOption("1920x1080");
  await page.getByTestId("rp-start").click();
  await page.getByTestId("rp-err-start-720").click();
  await expect.poll(() => starts.map((s) => s.height)).toEqual([1080, 720]);
  // Tried and refused too: not offered again. Settings still say 1080p.
  await expect(page.getByText("The PS4 refused that picture size.", { exact: false })).toBeVisible();
  await expect(page.getByTestId("rp-err-start-720")).toHaveCount(0);
  await expect(page.getByLabel("Picture", { exact: true })).toHaveValue("1920x1080");
  expect(TEST_PS4.addr).toBe(starts[0].addr);
});

/** Set up on a PS4 whose user has no account ID, then (`given`) has one and is signed in. */
async function settingUp(page: Page) {
  const s = { account: false, signedIn: false, on: false, paired: false };
  const posts: { path: string; body: Record<string, unknown> }[] = [];
  await mockEngine(page, (path, req) => {
    if (req.method() === "POST") posts.push({ path, body: bodyOf(req) });
    if (path === "/api/ps4/rp/status")
      return { body: { registered: s.paired, auto_pair: true, session: "idle", users: s.paired ? [{ id: "0a1b2c3d", name: "Player", chosen: true }] : [] } };
    if (path === "/api/ps4/rp/signed-in")
      return { body: { signed_in: true, user_id: 268435457, name: "Player", has_account: s.account, paired: null, users: [] } };
    if (path === "/api/ps4/rp/readiness")
      return { body: { ok: true, foreground: 268435457, slot: 1, account_id: s.account ? "0123456789abcdef" : "", slots: [{ slot: 1, user_id: 268435457 }] } };
    if (path === "/api/ps4/np/state" && s.signedIn)
      return {
        body: {
          ok: true, slot: 1, user_id: 268435457, activated: true, signed_in: true, online_id: "player", dob: "", sub_account: 0, offline_adult: null, age: null, login_flag: 6,
          files: { auth_dat: true, config_dat: true, account_dat: true, token_dat: true }, backup: false, backup_slot: 0,
        },
      };
    if (path === "/api/ps4/users/activate") {
      s.account = true;
      return undefined;
    }
    if (path === "/api/ps4/rp/pair") {
      const on = bodyOf(req).turn_on_remote_play === true;
      if (!s.on && !on) return { status: 409, body: { error: "Remote Play is off on this PS4", reason: "remote_play_off" } };
      s.on = true;
      s.paired = true;
      return { body: { ok: true, nickname: "PS4-123" } };
    }
    return undefined;
  });
  return { s, posts };
}

test("Set up gives the user an account ID right there, made up by the app", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const { posts } = await settingUp(page);
  await openScreen(page, "/play/setup", "Set up Play");
  await expect(page.locator('[data-step="account"]')).toHaveAttribute("data-state", "todo");
  await page.getByTestId("play-setup-account-give").click();
  const ask = page.getByRole("dialog");
  await expect(ask).toContainText("The PS4 gets an account ID for this user");
  // Nothing is written before the yes; none typed, so the engine makes one up.
  expect(posts.filter((p) => p.path === "/api/ps4/users/activate")).toEqual([]);
  await ask.getByRole("button", { name: "Activate offline" }).click();
  await expect(page.getByText("is activated with account ID 0123456789abcdef", { exact: false })).toBeVisible();
  await expect(page.locator('[data-step="account"]')).toHaveAttribute("data-state", "ok");
  expect(posts.find((p) => p.path === "/api/ps4/users/activate")?.body).toEqual({ addr: TEST_PS4.addr, slot: 1, replace: false, user_id: 268435457 });
  expect(errors).toEqual([]);
});

test("Set up turns Remote Play on and pairs with one button, after the question", async ({ page }) => {
  const { allow } = watchErrors(page);
  allow(/409/);
  await seedConsole(page);
  const { s, posts } = await settingUp(page);
  s.account = true;
  s.signedIn = true;
  await openScreen(page, "/play/setup", "Set up Play");
  await page.getByTestId("play-setup-service-pair").click();
  const ask = page.getByRole("alertdialog");
  await expect(ask).toContainText("Turn on Remote Play on the PS4?");
  await ask.getByRole("button", { name: "Turn on and pair" }).click();
  await expect(page.locator('[data-step="service"]')).toHaveAttribute("data-state", "ok");
  await expect(page.locator('[data-step="pair"]')).toHaveAttribute("data-state", "ok");
  expect(posts.filter((p) => p.path === "/api/ps4/rp/pair")).toHaveLength(2);
});
