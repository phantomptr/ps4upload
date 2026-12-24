// Play › Play Room against the made-up engine (fixtures/engine.ts): creating, opening and closing
// your room, passing the PS4's one controller to someone watching and taking it back, the room's
// settings and friends' consoles, the Rooms list (Public and Private tabs, friends' rooms) and
// /rooms. No engine runs and no console or hub is contacted: the hub's own address is refused
// outright.
import { expect, test, type Page, type Request } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";
import { streamSocket } from "./fixtures/rooms";

const LOBBY = "L".repeat(22);
const FRIEND_LOBBY = "F".repeat(22);

/** The engine's room as GET /api/join answers it, changed by the calls the page makes. */
function roomEngine() {
  const s = {
    open: false,
    registered: true,
    /** Ben watches from the moment the room opens. */
    ben: true,
    session: "idle",
    holder: null as null | "Ben",
    viewers: 16,
    chat: "on",
    friends: [{ id: "f1", name: "Ann", console: TEST_PS4.addr, made_unix: 1_700_000_000, last_unix: 1_765_000_000, can_invite: false }],
    calls: [] as Array<{ path: string; body: Record<string, unknown> }>,
  };
  const state = () => ({
    open: s.open,
    console: TEST_PS4.addr,
    playing: s.session === "streaming",
    invite: s.open
      ? { key: "0f".repeat(16), code: "K7M2QX", url: "https://ps4upload.phantomptr.com/join/#room=abc&k=def&hub=ps4hub.phantomptr.com", urls: [], expires_in_s: 1800 }
      : null,
    guests: s.holder ? [{ id: 2, name: "Ben", player: 1, state: "playing", stream_seat: true, passed: true }] : [],
    viewers: s.open && s.ben && !s.holder ? [{ id: 2, name: "Ben", state: "watching", can_play: true }] : [],
    asks: [],
    settings: { max_players: 1, internet_invites: true, invites: "wifi" },
    room: { name: "Sam's room", visibility: "private", viewers_max: s.viewers, chat: s.chat, voice: "off" },
    room_saved: { name: null, name_default: "Sam's room", player: null, player_default: "Sam", visibility: "private", size: 2, watch_only: false },
  });
  const answer = (path: string, req: Request) => {
    if (path === "/api/ps4/rp/status") return { body: { registered: s.registered, nickname: "PS4-123", session: s.session, session_id: 1 } };
    if (path === "/api/ps4/rp/start") {
      s.session = "streaming";
      return { body: { ok: true, width: 1280, height: 720, fps: 30 } };
    }
    if (!path.startsWith("/api/join")) return undefined;
    const body = (req.postDataJSON() ?? {}) as Record<string, unknown>;
    if (req.method() === "POST") s.calls.push({ path, body });
    if (path === "/api/join/open") s.open = true;
    if (path === "/api/join/close") {
      // The engine's "friends playing" guard: with a friend playing it closes only after a yes.
      if (s.holder && body.confirm_friends !== true)
        return { status: 409, body: { error: "friends_playing", code: "friends_playing", friends: [s.holder], console: TEST_PS4.addr, message: "Friends are playing on this PS4. Stop anyway?" } };
      s.open = false;
      s.holder = null;
    }
    if (path === "/api/join/seat") s.holder = body.to === "pass" ? "Ben" : null;
    if (path === "/api/join/room" && typeof body.viewers === "number") s.viewers = body.viewers;
    if (path === "/api/join/comms" && typeof body.chat === "string") s.chat = body.chat;
    if (path === "/api/join/friends/forget") s.friends = s.friends.filter((f) => f.id !== body.id);
    if (path === "/api/join/friends") return { body: { friends: s.friends } };
    if (path === "/api/join/history") return { body: { players: [] } };
    if (path === "/api/join" || path === "/api/join/open" || path === "/api/join/close" || path === "/api/join/invite") return { body: state() };
    if (path === "/api/join/room" || path === "/api/join/comms") return { body: { ok: true, room: state().room } };
    if (path === "/api/join/rooms/status")
      return { body: { every_s: 60, rooms: { [FRIEND_LOBBY]: { listed: false, locked: false, slots: [1, 2], pw: false, proto: 2, viewers: [0, 4] } } } };
    if (path === "/api/join/rooms") {
      const q = new URL(req.url()).searchParams;
      if (q.get("only") === "locked")
        return { body: { rooms: [{ locked: true, lid: "P".repeat(16), slots: [1, 2], game: { title: "Bloodborne" }, age_s: 600 }], next: null, private: { rooms: 1, players: 1 }, proto: { min: 1, latest: 2 } } };
      return {
        body: {
          rooms: [{ room: LOBBY, name: "Friday games", host: "Sam", tag: "4F2A", slots: [1, 2], proto: 2, caps: ["viewers"], viewers: [0, 4], age_s: 60 }],
          next: null,
          proto: { min: 1, latest: 2 },
        },
      };
    }
    return { body: { ok: true } };
  };
  return { s, answer };
}

/** No real hub: what falls back to the hub's own address (an ask the engine didn't answer, such
 *  as one cut short when /rooms moves to Play) gets an empty answer here. */
async function noHub(page: Page): Promise<void> {
  await page.route(/^https:\/\/ps4hub\.phantomptr\.com\//, (route) => {
    const p = new URL(route.request().url()).pathname;
    const body = p === "/rooms/status" ? { every_s: 60, rooms: {} } : { rooms: [], next: null, proto: { min: 1, latest: 2 } };
    return route.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify(body) });
  });
}

/** "Share your screen with a friend": one press, and the room opens once Remote Play runs. */
async function createRoom(page: Page): Promise<void> {
  await expect(page.getByTestId("room-setup-summary")).toContainText("2 players · Private");
  await page.getByTestId("pt-start-invite").click();
  await expect(page.getByTestId("pt-panel")).toBeVisible();
}

test("Share your screen with a friend: from Home, one press ends with the link to send", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  await streamSocket(page);
  const eng = roomEngine();
  eng.s.ben = false;
  await mockEngine(page, eng.answer);
  await openScreen(page, "/home", "Home");
  await page.getByTestId("home-play-share").click();

  const card = page.getByTestId("pt-start");
  await expect(card.getByRole("heading", { name: "Share your screen with a friend" })).toBeVisible();
  // The friend needs a browser and nothing else; the app for the PS4 is folded and named optional.
  await expect(card).toContainText("they open it in any browser. Nothing to install.");
  await expect(page.getByTestId("room-play-app-fold")).toHaveText(/optional, not needed to share your screen/);
  // Nothing is open before the press.
  expect(eng.s.calls).toEqual([]);

  await page.getByTestId("pt-start-invite").click();
  const send = page.getByTestId("room-empty");
  await expect(send).toContainText("Send this link to your friend");
  // On screen, not somewhere under the picture that just started.
  await expect(send.getByTestId("pt-copy")).toBeInViewport();
  await expect(send.getByTestId("pt-url")).toContainText("ps4upload.phantomptr.com/join/");
  await send.getByTestId("pt-copy").click();
  await expect(send.getByTestId("pt-copy")).toHaveText("Copied");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("ps4upload.phantomptr.com/join/");
  expect(eng.s.calls.filter((c) => c.path === "/api/join/open")).toHaveLength(1);
  expect(errors).toEqual([]);
});

for (const width of [1280, 390])
  test(`Just watch: the room is opened so that friends only watch (${width}px)`, async ({ page }) => {
    const { errors } = watchErrors(page);
    await page.setViewportSize({ width, height: 844 });
    await seedConsole(page);
    await noHub(page);
    await streamSocket(page);
    const eng = roomEngine();
    eng.s.ben = false;
    await mockEngine(page, eng.answer);
    await openScreen(page, "/home", "Home");
    await page.getByTestId("home-play-share").click();
    const may = page.getByRole("group", { name: "What can your friend do?" });
    // As it always was, until the host picks otherwise.
    await expect(may.getByRole("radio", { name: /^Play together/ })).toBeChecked();
    await expect(page.getByTestId("room-local-mp-note")).toBeVisible();
    await may.getByRole("radio", { name: /^Just watch/ }).check();
    await expect(page.getByTestId("room-setup-summary")).toHaveText("Just watch · Private");
    // Nothing about taking turns with the controller: nobody plays.
    await expect(page.getByTestId("room-local-mp-note")).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await page.getByTestId("pt-start-invite").click();
    await expect(page.getByTestId("room-empty")).toContainText("Send this link to your friend");
    const open = eng.s.calls.filter((c) => c.path === "/api/join/open");
    expect(open).toHaveLength(1);
    expect(open[0].body.room).toMatchObject({ watch_only: true });
    expect(errors).toEqual([]);
  });

test("sharing with Play not set up: the button leads to Set up, which leads back", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  const eng = roomEngine();
  eng.s.registered = false;
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play", "Play");
  await expect(page.getByTestId("play-share-open")).toBeInViewport();
  await page.getByTestId("play-share-open").click();
  await expect(page.getByTestId("room-setup-left")).toContainText(/\d of \d steps are done/);
  await expect(page.getByTestId("pt-start-invite")).toHaveCount(0);
  // Said once on the page, not by the stream's card as well.
  await expect(page.getByTestId("play-open-setup")).toHaveCount(0);
  await page.getByTestId("room-setup-play").click();
  await expect(page.getByRole("heading", { level: 1, name: "Set up Play" })).toBeVisible();
  await expect(page.getByTestId("play-setup-to-share")).toHaveCount(0);
  eng.s.registered = true;
  await page.getByTestId("play-setup-to-share").click({ timeout: 15_000 });
  await expect(page.getByTestId("pt-start-invite")).toBeEnabled();
  expect(errors).toEqual([]);
});

test("looking at Your room while a stream runs opens no room", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  await streamSocket(page);
  const eng = roomEngine();
  eng.s.session = "streaming";
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Play");
  // The stream plays here, as it does when the Rooms tab is pressed while playing.
  await page.getByRole("button", { name: "Show it here" }).click();
  await expect(page.getByTestId("rp-toolbar")).toBeVisible();
  await expect(page.getByTestId("pt-start-invite")).toHaveText("Get the link");
  await page.waitForTimeout(2500);
  expect(eng.s.calls.map((c) => c.path)).toEqual([]);
  await page.getByTestId("pt-start-invite").click();
  await expect(page.getByTestId("pt-panel")).toBeVisible();
  expect(eng.s.calls.filter((c) => c.path === "/api/join/open")).toHaveLength(1);
  expect(errors).toEqual([]);
});

test("create your room, pass the controller to someone watching, take it back, close the room", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  await streamSocket(page);
  const eng = roomEngine();
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Play");

  // One controller on this PS4: no size to pick, one friend at a time.
  await expect(page.getByTestId("room-local-mp-note")).toContainText("One friend plays at a time");
  await page.getByTestId("room-setup-change").click();
  await expect(page.getByTestId("room-create")).toBeVisible();
  await expect(page.getByTestId("room-size")).toHaveCount(0);
  await createRoom(page);
  await expect(page.getByTestId("pt-url")).toContainText("ps4upload.phantomptr.com/join/");
  await expect(page.getByTestId("pt-qr")).toBeVisible();
  await expect(page.getByTestId("pt-code")).toHaveText("K7M-2QX");
  await expect(page.getByTestId("pt-player-1")).toContainText("You have the controller.");

  // Ben watches; the host passes him the PS4's controller, and takes it back.
  await page.getByTestId("pt-viewer").getByRole("button", { name: "Ben: more" }).click();
  await page.getByTestId("room-viewer-pass").click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/seat")?.body).toEqual({ addr: TEST_PS4.addr, id: 2, to: "pass" });
  await expect(page.getByTestId("pt-player-1")).toContainText("Ben");
  await page.getByTestId("pt-player-1").getByRole("button", { name: "Ben: more" }).click();
  await page.getByTestId("room-player-take1").click();
  await expect.poll(() => eng.s.calls.filter((c) => c.path === "/api/join/seat").map((c) => c.body.to)).toEqual(["pass", "watch"]);
  await expect(page.getByTestId("pt-player-1")).toContainText("You have the controller.");

  // Closing asks first, and the room stays closed until a new one is opened.
  await page.getByTestId("pt-close").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Close room" }).click();
  await expect(page.getByTestId("pt-room-closed")).toBeVisible();
  expect(eng.s.calls.map((c) => c.path)).toContain("/api/join/close");
  expect(errors).toEqual([]);
});

test("room settings: viewers, chat and the room's name go to the engine; a friend is forgotten", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  const eng = roomEngine();
  eng.s.open = true;
  eng.s.session = "streaming";
  await streamSocket(page);
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Play");

  await page.getByTestId("room-settings-toggle").click();
  await page.getByTestId("room-settings-viewers-2").click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/room")?.body).toMatchObject({ addr: TEST_PS4.addr, viewers: 2 });
  await expect(page.getByTestId("room-settings-viewers-2")).toHaveAttribute("aria-checked", "true");
  await page.getByTestId("room-settings-advanced-toggle").click();
  await page.getByTestId("room-settings-chat-quick").click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/comms")?.body).toEqual({ addr: TEST_PS4.addr, chat: "quick" });
  const name = page.getByTestId("room-settings-name");
  await name.fill("Friday games");
  await name.blur();
  await expect.poll(() => eng.s.calls.some((c) => c.path === "/api/join/room" && c.body.name === "Friday games")).toBe(true);

  // Ann joined from her console before; her app takes no invites, so only Forget.
  await expect(page.getByTestId("pt-friend")).toContainText("Ann");
  await expect(page.getByTestId("pt-friend-send")).toHaveCount(0);
  await page.getByTestId("pt-friend-forget").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Forget" }).click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/friends/forget")?.body).toEqual({ id: "f1" });
  await expect(page.getByTestId("pt-friends")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("/rooms opens Play on its Rooms tab: public rooms, the Private tab, friends' rooms", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  // A host whose room was opened from this app before, and the notice already accepted.
  await page.addInitScript(
    ([lobby]) => {
      localStorage.setItem("ps4upload.rooms.played", JSON.stringify([{ lobby, host: "Ann", tag: "1A2B", rtts: [], at: Date.now() }]));
      localStorage.setItem("ps4upload.rooms.notice", "1");
    },
    [FRIEND_LOBBY],
  );
  await mockEngine(page, roomEngine().answer);
  await openScreen(page, "/rooms", "Play");
  await expect(page).toHaveURL(/\/play\?mode=rooms$/);
  // The stream stays mounted but hidden while Rooms shows.
  await expect(page.getByTestId("play-stream-area")).toBeHidden();

  await expect(page.getByTestId("room-card-title")).toContainText("Friday games");
  // Ann's room is open: join it from Friends.
  await expect(page.getByTestId("rooms-friend")).toContainText("Ann's room is open");
  await expect(page.getByTestId("rooms-friend-join")).toBeEnabled();

  // The Private tab: only that people are playing.
  await page.getByTestId("rooms-tab-private").click();
  await expect(page.getByTestId("rooms-private-summary")).toContainText("1 private game running now");
  await expect(page.getByTestId("room-locked-title")).toContainText("Bloodborne");
  await page.getByTestId("rooms-tab-public").click();

  // A room opens in the app: its password or name is asked, then the game's own view shows.
  await page.getByRole("radio", { name: "Join with a code/link" }).click();
  await expect(page.getByTestId("join-a-friend")).toBeVisible();
  await page.getByTestId("join-app-name").fill("Kim");
  await page.getByTestId("join-link").fill("that is not a link at all");
  await page.getByTestId("join-app-go").click();
  await expect(page.getByText("That isn't a Play Room invite link.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("closing the room while a friend has the controller closes it after the yes", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  const eng = roomEngine();
  eng.s.open = true;
  eng.s.session = "streaming";
  eng.s.holder = "Ben";
  await streamSocket(page);
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Play");
  const panel = page.getByTestId("pt-panel");
  await expect(panel).toBeVisible();
  await expect(page.getByTestId("pt-player-1")).toContainText("Ben");
  await page.getByTestId("pt-close").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Close room" }).click();
  // The engine closes a room with a friend playing only when told the person said yes.
  await expect(page.getByTestId("pt-panel")).toHaveCount(0);
  expect(eng.s.calls.filter((c) => c.path === "/api/join/close").map((c) => c.body)).toEqual([{ addr: TEST_PS4.addr, confirm_friends: true }]);
  expect(errors).toEqual([]);
});
