// The website's screenshots (site/assets/shots), from the real app against the browser tests'
// made-up engine (e2e/fixtures/engine.ts). No engine runs, no PS4 is contacted, and every address
// but this computer's own is refused.
//
// What may be in a picture, checked on every change here:
//   - games: invented titles with drawn covers, with ids in the CUSA9xxxx range;
//   - people, rooms and consoles: none, or a made-up name; invite and share links are made up;
//   - addresses: 192.168.1.x;
//   - files: the owner's own backups, named after the game, never after a download or a release;
//   - no serial numbers, keys or tokens, and nothing from the computer that takes the pictures.
//
// Every language the app has gets its own set: English in out/, the others in out/<code>/.
// SHOT_LANGS=de,fr takes only those.
//
//   cd client && npm run build:vite && npx playwright test -c site-shots.config.ts && node site-shots/to-webp.mjs
import { expect, test, type Locator, type Page, type Request } from "@playwright/test";
import { mockEngine, type Answer } from "../e2e/fixtures/engine";

const ALL = "en,zh-CN,zh-TW,hi,es,ar,bn,pl,pt-BR,ru,ja,de,fr,ko,tr,vi,id,it,th,hu,fa";
const LANGS = (process.env.SHOT_LANGS ?? ALL).split(",");
const OUT = "site-shots/out";
const PS4 = { addr: "192.168.1.60", name: "PS4" };
const NOW = Date.UTC(2026, 10, 21, 18, 40);
const days = (n: number) => Math.floor(NOW / 1000) - n * 86400 - n * 4321;

/** The made-up games: id, title, size, version, and the two colours of its cover. */
const GAMES: [string, string, number, string, string, string][] = [
  ["CUSA90001", "Neon Drift", 38.2e9, "01.04", "#ff2d78", "#2b1b6b"],
  ["CUSA90002", "Skyward Isles", 31.7e9, "01.00", "#4cc9f0", "#1d3f72"],
  ["CUSA90003", "Iron Harbor", 23.9e9, "01.02", "#f4a259", "#5b2333"],
  ["CUSA90004", "Lumen Trail", 12.4e9, "01.00", "#e9ff70", "#0b6e4f"],
  ["CUSA90005", "Pocket Galaxy", 8.1e9, "01.11", "#b388eb", "#22223b"],
  ["CUSA90006", "Frostline", 27.5e9, "01.02", "#caf0f8", "#0077b6"],
  ["CUSA90007", "Ember Knights", 19.3e9, "01.32", "#ff7b00", "#370617"],
  ["CUSA90008", "Tidal Run", 6.6e9, "01.00", "#80ffdb", "#264653"],
  ["CUSA90009", "Clockwork Garden", 15.8e9, "01.01", "#d4a373", "#344e41"],
  ["CUSA90010", "Kite Season", 3.4e9, "01.00", "#ffd6a5", "#3a86ff"],
];

/** A drawn cover: two colours, a sun and hills, the title. */
function cover(id: string): string {
  const [, title, , , a, b] = GAMES.find((g) => g[0] === id) ?? GAMES[0];
  const words = title.split(" ");
  const turn = Number(id.slice(-2));
  return `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs>
<rect width="512" height="512" fill="url(#g)"/>
<circle cx="${150 + turn * 21}" cy="${130 + (turn % 4) * 20}" r="${70 + (turn % 3) * 18}" fill="#fff" opacity=".3"/>
<path d="M0 ${330 - turn * 5} Q 140 ${220 + turn * 8} 270 ${320 - turn * 4} T 512 ${270 + turn * 6} V512 H0Z" fill="${b}" opacity=".85"/>
<path d="M0 ${400 + turn * 2} Q 180 ${330 - turn * 3} 320 400 T 512 ${370 - turn * 2} V512 H0Z" fill="#000" opacity=".4"/>
${words.map((w, i) => `<text x="34" y="${440 - (words.length - 1 - i) * 58}" font-family="Helvetica, Arial, sans-serif" font-weight="800" font-size="56" fill="#fff">${w}</text>`).join("")}
</svg>`;
}

const games = GAMES.map(([title_id, name, size, version], i) => ({
  title_id,
  name,
  content_id: `UP9000-${title_id}_00-${name.replace(/ /g, "").toUpperCase().padEnd(16, "0")}`,
  version,
  kind: "game",
  size,
  location: i % 4 === 3 ? "extended" : "internal",
  installed_at: new Date(days(i * 6 + 2) * 1000).toISOString().slice(0, 19).replace("T", " "),
}));

const dir = (name: string, age: number) => ({ name, kind: "dir", size: 0, mtime: days(age) });
const pkg = (name: string, size: number, age: number) => ({ name: `${name}.pkg`, kind: "file", size, mtime: days(age) });
const FOLDER = [
  dir("GoldHEN", 40),
  dir("homebrew", 21),
  dir("updates", 6),
  pkg("Ember Knights", 19.3e9, 12),
  pkg("Frostline", 27.5e9, 9),
  pkg("Lumen Trail", 12.4e9, 18),
  pkg("Neon Drift", 38.2e9, 3),
  pkg("Skyward Isles", 31.7e9, 5),
  pkg("Tidal Run", 6.6e9, 24),
];

const move = (id: string, name: string, state: string, done: number, total: number, speed = 0) => ({
  id,
  addr: PS4.addr,
  src: `/Volumes/Games/${name}.pkg`,
  dest: "/data/pkg",
  state,
  bytes_done: done,
  bytes_total: total,
  files_done: state === "done" ? 1 : 0,
  files_total: 1,
  speed_bps: speed,
});
const TRANSFERS = [
  move("t1", "Neon Drift", "running", 24.6e9, 38.2e9, 58e6),
  move("t2", "Skyward Isles", "queued", 0, 31.7e9),
  move("t3", "Kite Season", "queued", 0, 3.4e9),
  move("t4", "Tidal Run", "done", 6.6e9, 6.6e9),
];

/** Your room, open: a link, a QR code and a room code (all made up), one friend watching and one
 *  asking. `open` turns true when the page presses Open room. */
const room = { open: false };
/** Home while an upload runs (the picture "home-now"): 37 percent of Neon Drift. */
const work = { on: false, asked: 0 };
const RUNNING = move("t1", "Neon Drift", "running", 13.65e9, 38.2e9, 58e6);
function roomState() {
  return {
    open: room.open,
    console: PS4.addr,
    playing: true,
    invite: room.open
      ? { key: "0f".repeat(16), code: "K7M2QX", url: "https://ps4upload.phantomptr.com/join/#room=Lm3TqXv9RkWz2HcYb7NdPa&k=example", urls: [], expires_in_s: 1800 }
      : null,
    guests: [],
    viewers: room.open ? [{ id: 2, name: "Ben", state: "watching", can_play: true }] : [],
    asks: room.open ? [{ id: 3, name: "Mia" }] : [],
    settings: { max_players: 1, internet_invites: true, invites: "wifi" },
    room: { name: "Friday games", visibility: "private", viewers_max: 4, chat: "on", voice: "off" },
    room_saved: { name: "Friday games", name_default: "Sam's room", player: "Sam", player_default: "Sam", visibility: "private", size: 2 },
  };
}

/** The public rooms list: made-up rooms, hosts and games. */
const listed = (n: number, name: string, host: string, game: string, players: number, watching: number, age_s: number) => ({
  room: String.fromCharCode(64 + n).repeat(22),
  name,
  host,
  tag: ["4F2A", "9C1D", "B07E", "2A6F"][n - 1],
  slots: [players, 2],
  proto: 2,
  caps: ["viewers"],
  viewers: [watching, 4],
  game: { title: game },
  age_s,
});
const ROOMS = [
  listed(1, "Friday games", "Sam", "Neon Drift", 1, 2, 1500),
  listed(2, "Harbor run", "Mia", "Iron Harbor", 1, 1, 420),
  listed(3, "Late night kites", "Ben", "Kite Season", 1, 0, 3900),
  listed(4, "Knights only", "Ana", "Ember Knights", 1, 3, 780),
];

/** A share of one game's save and screenshots, with a friend asking for the save. */
const SHARE = {
  id: "s1",
  state: "open",
  title: "Neon Drift",
  expires_in_s: 86_340,
  url: "https://ps4upload.phantomptr.com/share/#room=Qw8ErT5yUi2OpAs4DfGh6J&fp=example&hub=ps4hub.phantomptr.com",
  lan_url: null,
  works: "anywhere",
  items: [],
  requests: [{ request: 1, name: "Mia", wants: ["i1"], wants_names: ["Neon Drift"], state: "asking", bytes_done: 0, bytes_total: 0, why: null }],
};
const shot = (n: number) => ({
  path: `/user/av_contents/photo/Neon Drift/${n}.jpg`,
  name: `${n}.jpg`,
  kind: "photo",
  game: "Neon Drift",
  size: 2_400_000,
  mtime: days(n),
  location: "internal",
  deletable: false,
});

function answer(path: string, req: Request): Answer | undefined {
  if (path === "/api/join/open") room.open = true;
  if (path === "/api/join/friends") return { body: { friends: [] } };
  if (path === "/api/join/history") return { body: { players: [] } };
  if (path === "/api/join" || path === "/api/join/open" || path === "/api/join/invite") return { body: roomState() };
  if (path === "/api/join/hub-status") return { body: { state: "online", ms: 24, checked_at: NOW } };
  if (path === "/api/join/rooms/status") return { body: { every_s: 60, rooms: {} } };
  if (path === "/api/join/rooms") {
    if (new URL(req.url()).searchParams.get("only") === "locked") {
      return { body: { rooms: [], next: null, private: { rooms: 3, players: 5 }, proto: { min: 1, latest: 2 } } };
    }
    return { body: { rooms: ROOMS, next: null, proto: { min: 1, latest: 2 } } };
  }
  if (path.startsWith("/api/join")) return { body: { ok: true } };
  if (path === "/api/share" && req.method() === "GET") return { body: { shares: [], receives: [], history: [] } };
  if (path === "/api/share" || path.startsWith("/api/share/s1")) return { body: SHARE };
  switch (path) {
    case "/api/ps4/games":
      return { body: { games } };
    case "/api/ps4/fs/list":
      return { body: { path: "/data/pkg", entries: FOLDER, more: false } };
    case "/api/ps4/fs/freespace":
      return { body: { free: 412e9, total: 862e9, usable: 402e9, reserve: 10e9 } };
    case "/api/transfers":
      return { body: { transfers: work.on ? [{ ...RUNNING, bytes_done: RUNNING.bytes_done + 87e6 * work.asked++ }] : TRANSFERS } };
    case "/api/ps4/notif/list":
      return { body: { ok: true, notifications: [], next_seq: 0 } };
    case "/api/ps4/rp/status":
      return { body: { registered: true, nickname: "PS4", session: "idle" } };
    case "/api/ps4/saves": {
      const save = (title_id: string, size: number) => ({ user: "10000001", title_id, size, saves: [{ name: "SAVE0", size, complete: true }] });
      return { body: { titles: [save("CUSA90001", 12_582_912), save("CUSA90003", 6_291_456), save("CUSA90007", 3_145_728)] } };
    }
    case "/api/ps4/captures":
      return { body: { items: [shot(1), shot(2), shot(3)], truncated: false } };
    default:
      return undefined;
  }
}

async function open(page: Page, lang: string, theme: string, s: Shot) {
  const { route, tv = false } = s;
  room.open = false;
  work.on = !!s.working;
  work.asked = 0;
  // While an upload runs the clock runs too: its speed comes from what was sent since.
  if (s.working) await page.clock.install({ time: NOW });
  else await page.clock.setFixedTime(NOW);
  await page.addInitScript(
    ({ ps4, lang, theme, tv, working }) => {
      localStorage.setItem("ps4upload.consoles.v1", JSON.stringify({ consoles: [ps4], selected: ps4.addr }));
      localStorage.setItem("ps4upload.lang", lang);
      localStorage.setItem("ps4upload.settings.v1", JSON.stringify({ theme }));
      if (tv) localStorage.setItem("ps4upload.tv_mode.v1", "on");
      if (working) localStorage.setItem("ps4upload.activity.v1", JSON.stringify([working]));
    },
    {
      ps4: { ...PS4, name: s.named ?? PS4.name },
      lang,
      theme,
      tv,
      working: s.working && {
        id: "a1",
        kind: "upload",
        label: "Neon Drift.pkg",
        addr: PS4.addr,
        startedAt: +NOW - 245_000,
        endedAt: null,
        outcome: "running",
        bytes: RUNNING.bytes_done,
        totalBytes: RUNNING.bytes_total,
        transfers: [RUNNING.id],
      },
    },
  );
  // Nothing outside this computer is asked.
  await page.route((url) => url.hostname !== "127.0.0.1", (r) => r.abort());
  await mockEngine(page, answer);
  await page.route("**/api/ps4/games/icon*", (r) =>
    r.fulfill({ contentType: "image/svg+xml", body: cover(new URL(r.request().url()).searchParams.get("title_id") ?? "") }),
  );
  await page.route("**/api/collection/games/*/cover*", (r) =>
    r.fulfill({ contentType: "image/svg+xml", body: cover(/games\/([A-Z0-9]+)\/cover/.exec(r.request().url())?.[1] ?? "") }),
  );
  await page.goto(tv ? "/" : `/#${route}`);
  if (!tv) await expect(page.getByRole("heading", { level: 1 }).first()).toBeAttached();
}

/** A picture: its name, the screen, something that shows once it is ready, and what to press
 *  first (by test id, so it works in every language). */
interface Shot {
  name: string;
  route: string;
  ready: (page: Page) => Locator;
  before?: (page: Page) => Promise<void>;
  tv?: boolean;
  /** An upload runs. */
  working?: boolean;
  /** What the PS4 is called here. */
  named?: string;
}
const SHOTS: Shot[] = [
  { name: "home", route: "/home", ready: (p) => p.getByText("Neon Drift").first() },
  {
    name: "home-now",
    route: "/home",
    working: true,
    before: async (p) => {
      await expect(p.getByTestId("home-now-art").locator("img")).toBeVisible();
      for (let i = 0; i < 6; i++) {
        await p.clock.runFor(1500);
        await p.waitForTimeout(60);
      }
    },
    ready: (p) => p.getByTestId("home-now-pct"),
  },
  // The Ask bar: a sentence, and the one button that does it. English is understood in every language.
  {
    name: "ask",
    route: "/home",
    named: "Living Room",
    before: async (p) => {
      await expect(p.getByText("Neon Drift").first()).toBeVisible();
      await p.keyboard.press("Control+k");
      await p.getByRole("dialog").getByRole("combobox").or(p.getByRole("dialog").getByRole("textbox")).first().fill("wake the living room");
    },
    ready: (p) => p.getByTestId("ask-go"),
  },
  { name: "games", route: "/games", ready: (p) => p.getByText("Neon Drift").first() },
  { name: "files", route: "/files?path=%2Fdata%2Fpkg", ready: (p) => p.getByText("Neon Drift.pkg").first() },
  { name: "transfers", route: "/transfers", ready: (p) => p.getByText("Neon Drift.pkg").first() },
  // Play › Play Room › Your room, opened: the invite, a friend watching and one asking.
  {
    name: "room",
    route: "/play?mode=together",
    before: async (p) => {
      room.open = true;
      await expect(p.getByTestId("pt-qr")).toBeVisible();
      // The room's panel, not the empty picture above it.
      await p.getByTestId("pt-panel").evaluate((el) => el.scrollIntoView({ block: "start" }));
    },
    ready: (p) => p.getByTestId("pt-qr"),
  },
  // Share, after the link is made: its QR code and a friend asking.
  {
    name: "share",
    route: "/saves",
    before: async (p) => {
      await p.getByTestId("save-share").first().click();
      await p.getByTestId("share-go").click();
    },
    ready: (p) => p.getByTestId("share-qr"),
  },
  // Play › Play Room › Rooms: the public rooms open now.
  { name: "rooms", route: "/rooms", ready: (p) => p.getByText("Friday games").first() },
  { name: "connection", route: "/connection", ready: (p) => p.getByText("192.168.1.60").first() },
  { name: "workshop", route: "/workshop", ready: (p) => p.getByRole("heading", { level: 1 }).first() },
  // Play › Set up: the checklist, with the steps the PS4 answers ticked.
  {
    name: "setup",
    route: "/play/setup",
    ready: (p) => p.getByTestId("play-setup"),
  },
  // TV mode's one screen: the PS4 and a big Play button.
  { name: "tv", route: "/", tv: true, ready: (p) => p.getByTestId("tv-play") },
];
/** The same app on a phone (390 x 844 points). */
const PHONE_SHOTS: Shot[] = [
  { name: "m-home", route: "/home", ready: (p) => p.getByText("Neon Drift").first() },
  { name: "m-games", route: "/games", ready: (p) => p.getByText("Neon Drift").first() },
  { name: "m-transfers", route: "/transfers", ready: (p) => p.getByText("Neon Drift.pkg").first() },
  { name: "m-files", route: "/files?path=%2Fdata%2Fpkg", ready: (p) => p.getByText("Neon Drift.pkg").first() },
];

function take(lang: string, theme: "dark" | "light", s: Shot) {
  const out = lang === "en" ? OUT : `${OUT}/${lang}`;
  test(`${lang} ${s.name} (${theme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
    await open(page, lang, theme, s);
    await s.before?.(page);
    await expect(s.ready(page)).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("lang", lang);
    // Every cover drawn, every font in.
    await page.waitForLoadState("networkidle");
    await page.evaluate(() => document.fonts.ready.then(() => undefined));
    await page.screenshot({ path: `${out}/${s.name}-${theme}.png`, animations: "disabled", caret: "hide" });
  });
}

for (const lang of LANGS) {
  for (const theme of ["dark", "light"] as const) {
    for (const s of SHOTS) take(lang, theme, s);
  }
}
test.describe("phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  for (const lang of LANGS) {
    for (const theme of ["dark", "light"] as const) {
      for (const s of PHONE_SHOTS) take(lang, theme, s);
    }
  }
});
