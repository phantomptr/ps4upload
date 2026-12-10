// Made-up rooms with people in them, and a stream that plays: what the Rooms list, the website's
// Rooms page and Play's stage show when they are not empty. No hub and no console is contacted.
import type { Page, Request } from "@playwright/test";
import { TEST_PS4, type Answer } from "./engine";

const id = (c: string) => c.repeat(22);

/** The hub's public list: a plain room, long names, a full one, one with a password, one with
 *  viewers, one from an older app. */
export const PUBLIC_ROOMS = [
  { room: id("A"), name: "Friday games", host: "Sam", tag: "4F2A", slots: [1, 2], proto: 2, caps: ["viewers"], viewers: [0, 4], age_s: 60, game: { title: "Bloodborne", id: "CUSA00900" }, lang: "en", est_ms: 24, net: "o" },
  { room: id("B"), name: "Wochenend-Koop mit sehr langem Raumnamen!!", host: "Maximilian-Alexander", tag: "9C1D", slots: [3, 4], proto: 2, caps: ["viewers"], viewers: [12, 16], age_s: 5400, game: { title: "Overcooked! All You Can Eat: Extra Helpings Edition", id: "CUSA20000" }, lang: "de", est_ms: 180, net: "m" },
  { room: id("C"), name: "غرفة اللعب", host: "ليلى", tag: "77AB", slots: [2, 2], proto: 2, caps: [], age_s: 900, game: { title: "FIFA 23", id: "CUSA30000" }, lang: "ar", est_ms: 95 },
  { room: id("D"), name: "Locked lounge", host: "Robin", tag: "0E0E", slots: [1, 4], proto: 2, caps: ["viewers"], viewers: [1, 8], pw: true, age_s: 300, est_ms: 310, net: "s" },
  { room: id("E"), name: "Quiet room", host: "Kim", tag: "1234", slots: [1, 2], proto: 2, caps: [], age_s: 30 },
  { room: id("F"), name: "Old app", host: "Pat", tag: "ABCD", slots: [1, 2], proto: 1, caps: [], age_s: 12000, game: { title: "Rocket League", id: null } },
];

/** The Private tab's locked cards. */
export const LOCKED_ROOMS = [
  { locked: true, lid: "P".repeat(16), slots: [1, 2], game: { title: "Bloodborne" }, age_s: 600 },
  { locked: true, lid: "Q".repeat(16), slots: [4, 4], game: { title: "A Way Out" }, age_s: 7200 },
  { locked: true, lid: "R".repeat(16), slots: [1, 4], age_s: 60 },
];

export const ROOMS_LIST = { rooms: PUBLIC_ROOMS, next: null, proto: { min: 1, latest: 2 } };

/** The engine's answers for Play › Play Room: your room is open with two players, two people
 *  watching and one asking to play; the hub's list through the engine. Undefined for other paths. */
export function busyRoom(path: string, req: Request): Answer | undefined {
  if (!path.startsWith("/api/join")) return undefined;
  const room = { name: "Sam's room", visibility: "public", viewers_max: 16, chat: "on", voice: "off" };
  const state = {
    open: true,
    console: TEST_PS4.addr,
    playing: true,
    invite: { key: "0f".repeat(16), code: "K7M2QX", url: "https://ps4upload.phantomptr.com/join/#room=abc&k=def&hub=ps4hub.phantomptr.com", urls: [], expires_in_s: 1800 },
    guests: [
      { id: 2, name: "Ben", player: 1, state: "playing", stream_seat: true, passed: true },
      { id: 3, name: "Maximilian-Alexander von Hohenberg", player: 2, state: "playing", stream_seat: true, passed: false },
    ],
    viewers: [
      { id: 4, name: "Ann", state: "watching", can_play: true },
      { id: 5, name: "ليلى", state: "watching", can_play: false },
    ],
    asks: [{ id: 6, name: "Robin", wants: "play" }],
    settings: { max_players: 4, internet_invites: true, invites: "wifi" },
    room,
    room_saved: { name: null, name_default: "Sam's room", player: null, player_default: "Sam", visibility: "public", size: 4 },
  };
  if (path === "/api/join/friends")
    return { body: { friends: [{ id: "f1", name: "Ann", console: TEST_PS4.addr, made_unix: 1_700_000_000, last_unix: 1_765_000_000, can_invite: false }] } };
  if (path === "/api/join/history") return { body: { players: [] } };
  if (path === "/api/join/rooms/status") return { body: { every_s: 60, rooms: {} } };
  if (path === "/api/join/rooms") {
    const only = new URL(req.url()).searchParams.get("only");
    if (only === "locked") return { body: { rooms: LOCKED_ROOMS, next: null, private: { rooms: 3, players: 6 }, proto: { min: 1, latest: 2 } } };
    return { body: ROOMS_LIST };
  }
  if (path === "/api/join/room" || path === "/api/join/comms") return { body: { ok: true, room } };
  if (path === "/api/join" || path === "/api/join/open" || path === "/api/join/invite") return { body: state };
  return { body: { ok: true } };
}

/** The website's Rooms page asks the hub itself: the same list, from the hub's address. */
export async function busyHub(page: Page): Promise<void> {
  await page.route(/^https:\/\/ps4hub\.phantomptr\.com\//, (route) => {
    const p = new URL(route.request().url());
    const body =
      p.pathname === "/rooms/status"
        ? { every_s: 60, rooms: {} }
        : p.searchParams.get("only") === "locked"
          ? { rooms: LOCKED_ROOMS, next: null, private: { rooms: 3, players: 6 }, proto: { min: 1, latest: 2 } }
          : ROOMS_LIST;
    return route.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify(body) });
  });
  await page.route(/\/site\/rooms\/hub\.json$/, (route) => route.fulfill({ status: 200, contentType: "application/json", body: "{}" }));
}

/** A paired PS4 whose Remote Play session streams: Play shows its stage (no picture: nothing
 *  sends video). Use with `mockEngine(page, (p) => streaming(p) ?? ...)`. */
export function streaming(path: string): Answer | undefined {
  if (path === "/api/ps4/rp/status") return { body: { registered: true, nickname: "PS4-123", session: "streaming", session_id: 1 } };
  return undefined;
}

/** The stream's socket: says "streaming" and takes what the page sends. */
export async function streamSocket(page: Page): Promise<void> {
  await page.routeWebSocket(/\/api\/ps4\/rp\/ws/, (ws) => {
    ws.onMessage(() => undefined);
    ws.send(JSON.stringify({ stage: "streaming" }));
  });
}
