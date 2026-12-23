// What friends and phones ask while you are anywhere in the app, a PS4 whose helper gives every
// friend a controller, a phone as a controller, and PS4Upload Play on a PS4, against the made-up
// engine. No engine runs and no PS4 or hub is contacted.
import { expect, test, type Request } from "@playwright/test";
import { TEST_PS4, bodyOf, mockEngine, openScreen, seedConsole, watchErrors, type Answer } from "./fixtures/engine";
import { busyRoom, streamSocket, streaming } from "./fixtures/rooms";

/** Records the POSTs of /api/join and /api/ps4/rp/pad-link. */
function recorder() {
  const calls: { path: string; body: Record<string, unknown> }[] = [];
  return { calls, note: (path: string, req: Request) => void (req.method() === "POST" && calls.push({ path, body: bodyOf(req) })) };
}

test("a friend who asks to join is answered from any screen, and the bell keeps it", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const { calls, note } = recorder();
  let waiting = true;
  await mockEngine(page, (path, req): Answer | undefined => {
    note(path, req);
    if (path === "/api/join/decide") {
      waiting = false;
      return { body: { ok: true } };
    }
    if (path === "/api/join")
      return { body: { open: true, console: TEST_PS4.addr, guests: [], viewers: [], pending: waiting ? [{ id: 6, name: "Robin", role: "player", can_watch: true }] : [] } };
    return undefined;
  });
  await openScreen(page, "/files", "Files");
  const ask = page.getByTestId("play-ask");
  await expect(ask).toContainText("Robin wants to play with you");
  await ask.getByRole("button", { name: "Let in" }).click();
  await expect(ask).toHaveCount(0);
  expect(calls).toContainEqual({ path: "/api/join/decide", body: { addr: TEST_PS4.addr, id: 6, allow: true } });
  await openScreen(page, "/notifications", "Notifications");
  await expect(page.getByRole("main").getByText("Robin wants to play with you")).toBeVisible();
  expect(errors).toEqual([]);
});

test("with guest controllers every player is listed, and one moves to watching", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const { calls, note } = recorder();
  await mockEngine(page, (path, req): Answer | undefined => {
    note(path, req);
    const a = busyRoom(path, req);
    if (path === "/api/join")
      return {
        body: {
          ...(a!.body as object),
          max_guests: 3,
          settings: { max_players: 3, internet_invites: true, invites: "wifi" },
          guests: [
            { id: 2, name: "Ben", player: 2, state: "playing", pick: "picking", can_watch: true },
            { id: 3, name: "Ann", player: 3, state: "playing", pick: "user", plays_as: { id: 5, name: "Guest" }, can_watch: true },
          ],
        },
      };
    return a;
  });
  await openScreen(page, "/play?mode=together", "Play");
  const ben = page.getByTestId("pt-player-2");
  const ann = page.getByTestId("pt-player-3");
  await expect(ben).toContainText("Player 2");
  await expect(ben).toContainText("Ben is choosing who they are on the PS4");
  await expect(page.getByTestId("pt-player-4")).toContainText("Free");
  await expect(page.getByTestId("pt-players-title")).toContainText("Players (3 of");
  await ann.getByRole("button", { name: "Ann: more" }).click();
  await page.getByTestId("room-player-watch").click();
  await expect.poll(() => calls).toContainEqual({ path: "/api/join/seat", body: { addr: TEST_PS4.addr, id: 3, to: "watch" } });
  await page.getByTestId("room-settings-toggle").click();
  await page.getByTestId("room-settings-size-4").click();
  await expect.poll(() => calls).toContainEqual({ path: "/api/join/room", body: expect.objectContaining({ addr: TEST_PS4.addr, size: 4 }) });
  expect(errors).toEqual([]);
});

for (const width of [1440, 390]) {
  test(`a phone becomes a controller by its QR code, and one that asks is allowed (${width}px)`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await page.setViewportSize({ width, height: 844 });
    await seedConsole(page);
    await streamSocket(page);
    const { calls, note } = recorder();
    let open = false;
    await mockEngine(page, (path, req): Answer | undefined => {
      note(path, req);
      if (path.startsWith("/api/ps4/rp/pad-link")) {
        if (path === "/api/ps4/rp/pad-link" && req.method() === "POST") open = bodyOf(req).open === true;
        return {
          body: {
            open,
            url: open ? "http://192.168.1.5:19310/pad#t=abc" : null,
            urls: open ? ["http://192.168.1.5:19310/pad#t=abc", "http://10.0.0.5:19310/pad#t=abc"] : [],
            internet_invites: true,
            pads: open ? [{ id: 4, name: "iphone" }] : [],
            pending: open ? [{ id: 9, name: "Kim's phone", via: "lan" }] : [],
          },
        };
      }
      return streaming(path);
    });
    await openScreen(page, "/play", "Play");
    await page.getByRole("button", { name: "Show it here" }).click();
    // On the stream's bar, or in the menu under the picture on a phone.
    const more = page.getByTestId("rp-more");
    await expect(page.getByTestId("rp-toolbar")).toBeVisible();
    if (await more.isVisible()) {
      await more.click();
      await page.getByTestId("rp-menu-phones").click();
    } else {
      await page.getByTestId("rp-stage").hover();
      await page.getByTestId("rp-phones").click();
    }
    const panel = page.getByTestId("rp-phone-pads");
    await expect(panel.getByTestId("rp-pad-qr")).toBeVisible();
    await expect(panel.getByTestId("rp-pad-url")).toHaveText("http://192.168.1.5:19310/pad#t=abc");
    await expect(panel.getByTestId("rp-pad-list")).toContainText("iPhone");
    await panel.getByTestId("rp-pad-pending-allow").click();
    expect(calls).toContainEqual({ path: "/api/ps4/rp/pad-link/decide", body: { id: 9, allow: true } });
    const wide = await page.locator("[data-scroll-root]").evaluate((e) => e.scrollWidth - e.clientWidth);
    expect(wide).toBeLessThanOrEqual(0);
    await panel.getByTestId("rp-pad-link-close").click();
    await expect(panel).toHaveCount(0);
    expect(calls).toContainEqual({ path: "/api/ps4/rp/pad-link", body: { open: false, addr: TEST_PS4.addr } });
    expect(errors).toEqual([]);
  });
}

test("PS4Upload Play goes on the PS4 through the install list, and pairs by the TV's code", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const posted: { path: string; body: Record<string, unknown> }[] = [];
  await mockEngine(page, (path, req): Answer | undefined => {
    if (req.method() === "POST") posted.push({ path, body: bodyOf(req) });
    if (path === "/api/play/app/installed")
      return { body: { title_id: "FAKE99264", bundled: { version: "0.0.8", app_ver: "00.08", src: "https://example.com/play.pkg" }, installed: null, action: "install" } };
    if (path === "/api/play/app/paired")
      return { body: { apps: [], waiting: [{ console: TEST_PS4.addr, name: "Living room", code_display: "K7M-2QX" }], moves: [], locked_s: null } };
    if (path === "/api/play/app/pair_confirm") return { body: { ok: true, id: "a", console: TEST_PS4.addr, name: "Living room" } };
    return undefined;
  });
  await openScreen(page, "/play?mode=together", "Play");
  await page.getByTestId("room-play-app-fold").click();
  await page.getByTestId("play-app-install").click();
  await expect.poll(() => posted).toContainEqual({ path: "/api/queue", body: { addr: TEST_PS4.addr, kind: "install", request: { src: "https://example.com/play.pkg" } } });
  await expect(page.getByTestId("pa-confirm-row")).toContainText("K7M-2QX");
  await page.getByTestId("play-app-confirm").click();
  await expect(page.getByText("Paired with Living room.")).toBeVisible();
  expect(posted).toContainEqual({ path: "/api/play/app/pair_confirm", body: { console: TEST_PS4.addr } });
  expect(errors).toEqual([]);
});

test("rest mode asks first while friends play, and goes through after a yes", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/status of 409/);
  await seedConsole(page);
  const sent: string[] = [];
  await mockEngine(page, (path, req): Answer | undefined => {
    if (path !== "/api/ps4/power") return undefined;
    const confirmed = new URL(req.url()).searchParams.get("confirm_friends") === "1";
    sent.push(confirmed ? "confirmed" : "asked");
    return confirmed ? { body: { ok: true } } : { status: 409, body: { error: "friends_playing", code: "friends_playing", friends: ["Ann", "Ben"], console: TEST_PS4.addr } };
  });
  await openScreen(page, "/home", "Home");
  await page.getByRole("button", { name: "Rest mode" }).click();
  // Its own question, as always, then the one about friends.
  await page.getByRole("alertdialog").getByRole("button").last().click();
  const ask = page.getByRole("alertdialog", { name: "Ann, Ben are playing on this PS4. Stop anyway?" });
  await ask.getByRole("button", { name: "Stop anyway" }).click();
  await expect.poll(() => sent).toEqual(["asked", "confirmed"]);
  expect(errors).toEqual([]);
});
