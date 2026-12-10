// Play › Play Room against the made-up engine (fixtures/engine.ts): opening and closing your room,
// passing the PS4's one controller to someone watching and taking it back, the room's settings and
// Play again, the Rooms list (Public and Private tabs, friends' rooms) and /rooms. No engine runs
// and no console or hub is contacted: the hub's own address is refused outright.
import { expect, test, type Page, type Request } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const LOBBY = "L".repeat(22);
const FRIEND_LOBBY = "F".repeat(22);

/** The engine's room as GET /api/join answers it, changed by the calls the page makes. */
function roomEngine() {
  const s = {
    open: false,
    holder: null as null | "Ben",
    viewers: 16,
    chat: "on",
    friends: [{ id: "f1", name: "Ann", console: TEST_PS4.addr, made_unix: 1_700_000_000, last_unix: 1_765_000_000, can_invite: false }],
    calls: [] as Array<{ path: string; body: Record<string, unknown> }>,
  };
  const state = () => ({
    open: s.open,
    console: TEST_PS4.addr,
    playing: true,
    invite: s.open
      ? { key: "0f".repeat(16), code: "K7M2QX", url: "https://ps4upload.phantomptr.com/join/#room=abc&k=def&hub=ps4hub.phantomptr.com", urls: [], expires_in_s: 1800 }
      : null,
    guests: s.holder ? [{ id: 2, name: "Ben", player: 1, state: "playing", stream_seat: true, passed: true }] : [],
    viewers: s.open && !s.holder ? [{ id: 2, name: "Ben", state: "watching", can_play: true }] : [],
    asks: [],
    settings: { max_players: 1, internet_invites: true, invites: "wifi" },
    room: { name: "Sam's room", visibility: "private", viewers_max: s.viewers, chat: s.chat, voice: "off" },
    room_saved: { name: null, name_default: "Sam's room", player: null, player_default: "Sam", visibility: "private", size: 2 },
  });
  const answer = (path: string, req: Request) => {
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

/** The pages the app opened in the browser (window.open in a browser, the system browser in the app). */
async function catchOpened(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as { __opened: string[] };
    w.__opened = [];
    window.open = ((u: string) => {
      w.__opened.push(String(u));
      return null;
    }) as typeof window.open;
  });
}
const opened = (page: Page) => page.evaluate(() => (window as unknown as { __opened: string[] }).__opened);

test("open your room, pass the controller to someone watching, take it back, close the room", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  const eng = roomEngine();
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Play");

  const panel = page.getByTestId("pt-panel");
  await expect(panel).toHaveAttribute("data-open", "0");
  await expect(page.getByTestId("ps4-room-one-seat")).toContainText("One friend plays at a time");
  await page.getByTestId("room-open").click();
  await expect(panel).toHaveAttribute("data-open", "1");
  await expect(page.getByTestId("pt-url")).toContainText("ps4upload.phantomptr.com/join/");
  await expect(page.getByTestId("room-qr")).toBeVisible();
  await expect(page.getByTestId("pt-code")).toHaveText("K7M-2QX");
  await expect(page.getByTestId("ps4-room-controller-host")).toHaveText("You have the controller.");

  // Ben watches; the host passes him the PS4's controller.
  await page.getByTestId("pt-viewer").getByTestId("pt-pass").click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/seat")?.body).toEqual({ addr: TEST_PS4.addr, id: 2, to: "pass" });
  await expect(page.getByTestId("ps4-room-controller-holder")).toContainText("Ben has the controller");
  await page.getByTestId("pt-take-back").click();
  await expect.poll(() => eng.s.calls.filter((c) => c.path === "/api/join/seat").map((c) => c.body.to)).toEqual(["pass", "watch"]);
  await expect(page.getByTestId("ps4-room-controller-host")).toBeVisible();

  // Closing with someone in asks first.
  await page.getByTestId("room-close").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Close room" }).click();
  await expect(panel).toHaveAttribute("data-open", "0");
  expect(eng.s.calls.map((c) => c.path)).toContain("/api/join/close");
  expect(errors).toEqual([]);
});

test("room settings: viewers, chat and the room's name go to the engine; Play again forgets a friend", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  const eng = roomEngine();
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Play");
  await page.getByTestId("room-open").click();

  await page.getByTestId("room-settings-toggle").click();
  await expect(page.getByTestId("room-settings-body")).toBeVisible();
  await page.getByTestId("room-settings-viewers-2").click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/room")?.body).toMatchObject({ addr: TEST_PS4.addr, viewers: 2 });
  await expect(page.getByTestId("room-settings-viewers-2")).toHaveAttribute("aria-checked", "true");
  await page.getByTestId("room-settings-chat-quick").click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/comms")?.body).toEqual({ addr: TEST_PS4.addr, chat: "quick" });
  const name = page.getByTestId("room-settings-name");
  await name.fill("Friday games");
  await name.blur();
  await expect.poll(() => eng.s.calls.some((c) => c.path === "/api/join/room" && c.body.name === "Friday games")).toBe(true);
  // One that can't be a name says why and isn't sent.
  await name.fill("ab");
  await expect(page.getByTestId("room-settings-name-problem")).toBeVisible();

  // Play again: Ann played here before; her app takes no invites, so only Forget.
  const again = page.getByTestId("room-again-row");
  await expect(again).toContainText("Ann");
  await expect(page.getByTestId("room-again-send")).toHaveCount(0);
  await page.getByTestId("room-again-forget").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Forget" }).click();
  await expect.poll(() => eng.s.calls.find((c) => c.path === "/api/join/friends/forget")?.body).toEqual({ id: "f1" });
  await expect(page.getByTestId("room-again")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("/rooms opens Play on its Rooms tab: public rooms, the Private tab, friends' rooms", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  await catchOpened(page);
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
  await page.getByTestId("room-card-action").click();
  await expect.poll(() => opened(page)).toContainEqual(expect.stringContaining(`/join/#lobby=${LOBBY}`));

  // Ann's room is open: join it from Friends.
  await expect(page.getByTestId("rooms-friend")).toContainText("Ann's room is open");
  await page.getByTestId("rooms-friend-join").click();
  await expect.poll(() => opened(page)).toContainEqual(expect.stringMatching(new RegExp(`lobby=${FRIEND_LOBBY}.*via=friends`)));

  // The Private tab: only that people are playing.
  await page.getByTestId("rooms-tab-private").click();
  await expect(page.getByTestId("rooms-private-summary")).toContainText("1 private game running now");
  await expect(page.getByTestId("room-locked-title")).toContainText("Bloodborne");
  await page.getByTestId("rooms-tab-public").click();

  await page.getByTestId("rooms-code").click();
  await expect(page.getByTestId("join-friend")).toBeVisible();
  await page.getByTestId("join-friend-input").fill("hello there");
  await page.getByTestId("join-friend-go").click();
  await expect(page.getByTestId("join-friend-miss")).toHaveAttribute("data-why", "bad");
  expect(errors).toEqual([]);
});

test("a home network's link the app can't open says so, with the link to copy", async ({ page }) => {
  // A stand-in for the desktop app's bridge, which opens only the website's own pages.
  await page.addInitScript(() => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback: () => 0,
      unregisterCallback: () => {},
      convertFileSrc: (p: string) => p,
      invoke: async (cmd: string) => {
        if (cmd === "plugin:opener|open_url") throw new Error("Not allowed to open url");
        return null;
      },
    };
  });
  await seedConsole(page);
  await mockEngine(page);
  await page.goto("/#/play?mode=friend");
  await page.getByTestId("join-friend-input").fill("http://192.0.2.20:19123/join#i=0f0f0f0f0f0f0f0f");
  await page.getByTestId("join-friend-go").click();
  const said = page.getByTestId("join-friend-opened");
  await expect(said).toHaveAttribute("data-ok", "0");
  await expect(said).toContainText("The app can't open this link itself.");
  await expect(said).toContainText("http://192.0.2.20:19123/join#i=0f0f0f0f0f0f0f0f");
  await expect(said.getByRole("button", { name: "Copy link" })).toBeVisible();
});

test("closing the room while a friend has the controller closes it after the yes", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await noHub(page);
  const eng = roomEngine();
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Play");
  const panel = page.getByTestId("pt-panel");
  await page.getByTestId("room-open").click();
  await expect(panel).toHaveAttribute("data-open", "1");
  await page.getByTestId("pt-viewer").getByTestId("pt-pass").click();
  await expect(page.getByTestId("ps4-room-controller-holder")).toContainText("Ben has the controller");

  await page.getByTestId("room-close").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Close room" }).click();
  // The engine closes a room with a friend playing only when told the person said yes.
  await expect(panel).toHaveAttribute("data-open", "0");
  expect(eng.s.calls.filter((c) => c.path === "/api/join/close").map((c) => c.body)).toEqual([{ addr: TEST_PS4.addr, confirm_friends: true }]);
  expect(errors).toEqual([]);
});
