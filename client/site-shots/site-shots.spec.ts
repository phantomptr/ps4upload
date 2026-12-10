// The website's screenshots (site/assets/shots), from the real app against the browser tests'
// made-up engine (e2e/fixtures/engine.ts). No engine runs, no PS4 is contacted, and every address
// but this computer's own is refused.
//
// What may be in a picture, checked on every change here:
//   - games: invented titles with drawn covers, with ids in the CUSA9xxxx range;
//   - people and consoles: none, or a made-up name;
//   - addresses: 192.168.1.x;
//   - files: the owner's own backups, named after the game, never after a download or a release;
//   - no serial numbers, keys or tokens, and nothing from the computer that takes the pictures.
//
// Every language the app has gets its own set: English in out/, the others in out/<code>/.
// SHOT_LANGS=de,fr takes only those.
//
//   cd client && npm run build:vite && npx playwright test -c site-shots.config.ts && node site-shots/to-webp.mjs
import { expect, test, type Page } from "@playwright/test";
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

function answer(path: string): Answer | undefined {
  switch (path) {
    case "/api/ps4/games":
      return { body: { games } };
    case "/api/ps4/fs/list":
      return { body: { path: "/data/pkg", entries: FOLDER, more: false } };
    case "/api/ps4/fs/freespace":
      return { body: { free: 412e9, total: 862e9, usable: 402e9, reserve: 10e9 } };
    case "/api/transfers":
      return { body: { transfers: TRANSFERS } };
    case "/api/ps4/notif/list":
      return { body: { ok: true, notifications: [], next_seq: 0 } };
    default:
      return undefined;
  }
}

async function open(page: Page, lang: string, theme: string, route: string) {
  await page.clock.setFixedTime(NOW);
  await page.addInitScript(
    ({ ps4, lang, theme }) => {
      localStorage.setItem("ps4upload.consoles.v1", JSON.stringify({ consoles: [ps4], selected: ps4.addr }));
      localStorage.setItem("ps4upload.lang", lang);
      localStorage.setItem("ps4upload.settings.v1", JSON.stringify({ theme }));
    },
    { ps4: PS4, lang, theme },
  );
  // Nothing outside this computer is asked.
  await page.route((url) => url.hostname !== "127.0.0.1", (r) => r.abort());
  await mockEngine(page, answer);
  await page.route("**/api/ps4/games/icon*", (r) =>
    r.fulfill({ contentType: "image/svg+xml", body: cover(new URL(r.request().url()).searchParams.get("title_id") ?? "") }),
  );
  await page.goto(`/#${route}`);
  await expect(page.getByRole("heading", { level: 1 }).first()).toBeAttached();
}

/** Each picture: its name, the screen, and something that shows once it is ready. */
const SHOTS: [string, string, (page: Page) => ReturnType<Page["getByText"]>][] = [
  ["home", "/home", (p) => p.getByText("Neon Drift").first()],
  ["games", "/games", (p) => p.getByText("Neon Drift").first()],
  ["files", "/files?path=%2Fdata%2Fpkg", (p) => p.getByText("Neon Drift.pkg").first()],
  ["transfers", "/transfers", (p) => p.getByText("Neon Drift.pkg").first()],
];

for (const lang of LANGS) {
  const out = lang === "en" ? OUT : `${OUT}/${lang}`;
  for (const theme of ["dark", "light"] as const) {
    for (const [name, route, ready] of SHOTS) {
      test(`${lang} ${name} (${theme})`, async ({ page }) => {
        await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
        await open(page, lang, theme, route);
        await expect(ready(page)).toBeVisible();
        await expect(page.locator("html")).toHaveAttribute("lang", lang);
        // Every cover drawn, every font in.
        await page.waitForLoadState("networkidle");
        await page.evaluate(() => document.fonts.ready.then(() => undefined));
        await page.screenshot({ path: `${out}/${name}-${theme}.png`, animations: "disabled", caret: "hide" });
      });
    }
  }
}
