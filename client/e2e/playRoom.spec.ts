// Play › Play Room against the made-up engine (fixtures/engine.ts): opening and closing your room,
// passing the PS4's one controller to someone watching and taking it back, the Rooms list and
// /rooms. No engine runs and no console or hub is contacted.
import { expect, test, type Request } from "@playwright/test";
import { TEST_PS4, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

/** The engine's room as GET /api/join answers it, changed by the calls the page makes. */
function roomEngine() {
  const s = {
    open: false,
    holder: null as null | "Ben",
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
    room: { name: "Sam's room", visibility: "private", viewers_max: 16, chat: "on", voice: "off" },
  });
  const answer = (path: string, req: Request) => {
    if (!path.startsWith("/api/join")) return undefined;
    const body = (req.postDataJSON() ?? {}) as Record<string, unknown>;
    if (req.method() === "POST") s.calls.push({ path, body });
    if (path === "/api/join/open") s.open = true;
    if (path === "/api/join/close") {
      s.open = false;
      s.holder = null;
    }
    if (path === "/api/join/seat") s.holder = body.to === "pass" ? "Ben" : null;
    if (path === "/api/join" || path === "/api/join/open" || path === "/api/join/close" || path === "/api/join/invite") return { body: state() };
    if (path === "/api/join/rooms") return { body: { rooms: [], next: null } };
    return { body: { ok: true } };
  };
  return { s, answer };
}

test("open your room, pass the controller to someone watching, take it back, close the room", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const eng = roomEngine();
  await mockEngine(page, eng.answer);
  await openScreen(page, "/play?mode=together", "Remote Play");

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

test("/rooms opens Play on its Rooms tab", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, roomEngine().answer);
  await openScreen(page, "/rooms", "Remote Play");
  await expect(page).toHaveURL(/\/play\?mode=rooms$/);
  await expect(page.getByTestId("rooms-none")).toContainText("No public rooms right now.");
  // The stream stays mounted but hidden while Rooms shows.
  await expect(page.getByTestId("play-stream-area")).toBeHidden();
  await page.getByTestId("rooms-code").click();
  await expect(page.getByTestId("join-friend")).toBeVisible();
  await page.getByTestId("join-friend-input").fill("hello there");
  await page.getByTestId("join-friend-go").click();
  await expect(page.getByTestId("join-friend-miss")).toHaveAttribute("data-why", "bad");
  expect(errors).toEqual([]);
});
