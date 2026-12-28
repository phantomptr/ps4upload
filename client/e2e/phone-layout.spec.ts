// The app on a phone: nothing scrolls sideways, what a finger presses is big enough, and long
// translations (German, Russian and others, with a wide font as on Linux and some Android phones) are not
// cut. Against the made-up engine (fixtures/engine.ts); no console is contacted.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { mockEngine, seedConsole, watchErrors } from "./fixtures/engine";
import { PUBLIC_ROOMS, busyHub, busyRoom, streamSocket, streaming } from "./fixtures/rooms";

test.use({ viewport: { width: 360, height: 800 }, hasTouch: true, isMobile: true });

/** A wide font: the app's own font stack falls to whatever the system has. */
const WIDE_FONT = "*{font-family:Verdana,'DejaVu Sans',sans-serif!important}";

/** The screens a phone reaches most. */
const SCREENS = ["/home", "/games", "/files", "/files?view=search", "/files?view=space", "/send", "/console", "/connection", "/connection?tab=devices", "/connection?tab=health", "/volumes", "/faq", "/settings", "/more", "/shared-folders", "/share", "/mcp-api"];

async function start(page: Page, lang = "en") {
  await page.addInitScript((lang) => window.localStorage.setItem("ps4upload.lang", lang), lang);
  await seedConsole(page);
  await mockEngine(page);
}

/** The screen on show. Kept screens are hidden (layout/KeptScreens); React updates a hidden one
 *  when it is idle, so its attributes can lag for a moment: the visible one is the one on show. */
const shown = (page: Page): Locator => page.locator("[data-scroll-root]:visible");

async function sidewaysOverflow(page: Page): Promise<number> {
  return page.evaluate(() => {
    const root = [...document.querySelectorAll<HTMLElement>("[data-scroll-root]")].find((el) => el.offsetParent !== null);
    const doc = document.documentElement.scrollWidth - window.innerWidth;
    const screen = root ? root.scrollWidth - root.clientWidth : 0;
    return Math.max(doc, screen);
  });
}

/** Texts inside `scope` that are cut (wider or taller than their box), by their words. */
async function cutLabels(scope: Locator): Promise<string[]> {
  return scope.evaluateAll((els) =>
    els
      .filter((el) => (el as HTMLElement).offsetParent !== null)
      .filter((el) => el.scrollWidth > el.clientWidth + 1)
      .map((el) => el.textContent ?? ""),
  );
}

test("no screen scrolls sideways on a phone", async ({ page }) => {
  const { errors } = watchErrors(page);
  await start(page);
  for (const route of SCREENS) {
    await page.goto(`/#${route}`);
    // The screen on show (Files keeps its title for screen readers only on a phone).
    await expect(shown(page), route).toHaveAttribute("data-screen", route.split("?")[0]);
    await expect(shown(page).locator("h1, h2, h3").first(), route).toBeAttached();
    await page.waitForLoadState("networkidle");
    expect(await sidewaysOverflow(page), route).toBeLessThanOrEqual(0);
  }
  expect(errors).toEqual([]);
});

test("what a finger presses is big enough: the bottom bar, the top bar and tabs", async ({ page }) => {
  await start(page);
  await page.goto("/#/faq");
  await expect(shown(page).getByRole("heading", { level: 1, name: "Help" })).toBeVisible();
  const small: string[] = [];
  const check = async (what: Locator, minW: number, minH: number) => {
    const all = await what.all();
    expect(all.length, String(what)).toBeGreaterThan(0);
    for (const el of all) {
      if (!(await el.isVisible())) continue;
      const box = (await el.boundingBox())!;
      if (box.width < minW || box.height < minH) {
        small.push(`${(await el.getAttribute("aria-label")) ?? (await el.textContent())?.trim()} ${Math.round(box.width)}x${Math.round(box.height)}`);
      }
    }
  };
  // The bottom bar's screens.
  await check(page.locator("[data-bottom-nav] a"), 44, 44);
  // Help's tabs.
  await check(shown(page).getByRole("tab"), 44, 32);
  // The phone's top bar: the PS4 on show, refresh and notifications.
  await check(page.locator("[data-top-bar] button:visible"), 36, 36);
  expect(small).toEqual([]);
});

for (const lang of ["de", "ru", "hu", "pl", "fr"]) {
  test(`long ${lang} labels fit: the bottom bar, Help's and Connection's tabs`, async ({ page }) => {
    await start(page, lang);
    for (const wide of [false, true]) {
      await page.goto("/#/faq");
      if (wide) await page.addStyleTag({ content: WIDE_FONT });
      await expect(shown(page).getByRole("tab").first()).toBeVisible();
      expect(await cutLabels(shown(page).getByRole("tab")), `Help tabs${wide ? " (wide font)" : ""}`).toEqual([]);
      // The bottom bar shrinks its words to fit rather than cutting them.
      expect(await cutLabels(page.locator("[data-bottom-nav] a span:not([aria-hidden])")), `bottom bar${wide ? " (wide font)" : ""}`).toEqual([]);
      await page.goto("/#/connection");
      if (wide) await page.addStyleTag({ content: WIDE_FONT });
      await expect(shown(page).getByRole("tab").first()).toBeVisible();
      expect(await cutLabels(shown(page).getByRole("tab")), `Connection tabs${wide ? " (wide font)" : ""}`).toEqual([]);
      expect(await sidewaysOverflow(page)).toBeLessThanOrEqual(0);
    }
  });
}

test("Files is one flat list: rows a finger can press, each with its date, clear of the low bottom bar", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  const entries = [
    { name: "a-folder", kind: "dir", size: 0, mtime: 1765000000 },
    { name: "A-long-name-that-needs-two-lines-CUSA12345-A0100-V0100.pkg", kind: "file", size: 4096, mtime: 1765000000 },
    ...Array.from({ length: 30 }, (_, i) => ({ name: `file-${i}.bin`, kind: "file", size: 2048, mtime: 1765000000 })),
  ];
  await mockEngine(page, (path) => (path === "/api/ps4/fs/list" ? { body: { path: "/data", entries, more: false } } : undefined));
  await page.goto("/#/files?path=%2Fdata");
  const rows = shown(page).locator("[data-files-rows] > li");
  await expect(rows).toHaveCount(entries.length);
  const boxes = await Promise.all([0, 1, 2, 3].map(async (i) => (await rows.nth(i).boundingBox())!));
  for (const [i, b] of boxes.entries()) {
    expect(b.height, `row ${i}`).toBeGreaterThanOrEqual(48);
    if (i) expect(b.y - (boxes[i - 1].y + boxes[i - 1].height), `gap before row ${i}`).toBeLessThan(1);
    await expect(rows.nth(i).locator('[data-testid="files-row-date"]:visible')).toHaveCount(1);
  }
  expect(boxes[2].height).toBeLessThanOrEqual(56);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/files.png` });
  // The last row stops above the bar, which is low.
  await rows.last().scrollIntoViewIfNeeded();
  await shown(page).evaluate((el) => el.scrollTo(0, el.scrollHeight));
  const bar = (await page.locator("[data-bottom-nav]").boundingBox())!;
  expect(bar.height).toBeLessThanOrEqual(60);
  const end = (await rows.last().boundingBox())!;
  expect(end.y + end.height).toBeLessThanOrEqual(bar.y);
  expect(await sidewaysOverflow(page)).toBeLessThanOrEqual(0);
  expect(errors).toEqual([]);
});

test("a dialog's buttons are not under the bottom bar", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/fs/list"
      ? { body: { path: "/data", entries: [{ name: "note.txt", kind: "file", size: 5, mtime: 1700000000, mode: 438 }], more: false, total_scanned: 1 } }
      : undefined,
  );
  await page.goto("/#/files?path=%2Fdata");
  const bar = page.locator("[data-bottom-nav]");
  await expect(bar).toBeVisible();
  await page.getByRole("button", { name: "More for note.txt" }).click();
  await page.getByRole("menuitem", { name: "Delete", exact: true }).click();
  const cancel = page.getByRole("alertdialog").getByRole("button", { name: "Cancel" });
  await expect(cancel).toBeVisible();
  await expect(bar).toBeHidden();
  await cancel.click();
  await expect(bar).toBeVisible();
  expect(errors).toEqual([]);
});

// ---- rows with a name and buttons: the buttons go under the name, they do not squeeze it away

const LONG_PKG = "CUSA90011-Extraordinarily_Long_Adventures_Of_Captain_Wolfeschlegelsteinhausenbergerdorff_v01.32";
const queueItem = (p: Record<string, unknown>) => ({ console: "192.0.2.10", addr: "192.0.2.10", kind: "install", runs: 1, added_at_ms: 1, ...p });

test("Saves, the queue and Screenshots keep a game's name readable beside their buttons", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/saves")
      return { body: { titles: [{ user: "10c8cf6e", title_id: "CUSA00001", size: 100, saves: [{ name: "SAVE0", size: 100, complete: true }] }] } };
    if (path === "/api/ps4/games")
      return { body: { games: [{ title_id: "CUSA00001", name: "Neon Drift", version: "01.00", kind: "game", size: 1e9, location: "internal" }] } };
    if (path === "/api/queue")
      return {
        body: {
          items: [queueItem({ id: "q1", label: "Neon Drift.pkg", status: "queued", position: 0, request: { path: "/data/pkg/Neon Drift.pkg" } })],
          consoles: [{ console: "192.0.2.10", state: "running" }],
        },
      };
    if (path === "/api/ps4/captures")
      return {
        body: {
          items: ["Neon Drift", "The Extraordinarily Long Adventures of Captain Wolfeschlegelsteinhausenbergerdorff: Definitive Edition"].map((game, i) => ({
            path: `/user/av_contents/photo/${i}.jpg`, name: `${i}.jpg`, kind: "photo", game, size: 1, mtime: 1767225600, location: "internal", deletable: true,
          })),
          truncated: false,
        },
      };
    return undefined;
  });

  await page.goto("/#/saves");
  const save = shown(page).getByRole("listitem").filter({ hasText: "CUSA00001" }).getByText("Neon Drift", { exact: true });
  await expect(save).toBeVisible();
  expect((await save.boundingBox())!.width, "the save's game name").toBeGreaterThan(120);
  await expect(shown(page).getByRole("button", { name: "Back up", exact: true })).toBeVisible();

  await page.goto("/#/transfers");
  const queued = shown(page).getByText("Neon Drift.pkg", { exact: true }).first();
  await expect(queued).toBeVisible();
  expect((await queued.boundingBox())!.width, "the queued package's name").toBeGreaterThan(120);

  await page.goto("/#/captures");
  const label = shown(page).getByText("Game", { exact: true }).first();
  await expect(label).toBeVisible();
  // One line of small text, not a letter a line.
  expect((await label.boundingBox())!.height, 'the word "Game"').toBeLessThan(30);
  expect(await sidewaysOverflow(page)).toBeLessThanOrEqual(0);
  expect(errors).toEqual([]);
});

test("Games shows two covers a row, and Files gives a long name two lines", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await mockEngine(page, (path) => {
    if (path === "/api/ps4/games")
      return {
        body: { games: Array.from({ length: 4 }, (_, i) => ({ title_id: `CUSA0000${i + 1}`, name: `Game ${i + 1}`, version: "01.00", kind: "game", size: 1e9, location: "internal" })) },
      };
    if (path === "/api/ps4/fs/list")
      return {
        body: {
          path: "/data",
          entries: [1, 2].map((n) => ({ name: `${LONG_PKG}-part${n}.pkg`, kind: "file", size: 5e9, mtime: 1700000000, mode: 438 })),
          more: false,
          total_scanned: 2,
        },
      };
    return undefined;
  });
  await page.goto("/#/games");
  const first = (await shown(page).getByRole("button", { name: /Game 1/ }).first().boundingBox())!;
  const second = (await shown(page).getByRole("button", { name: /Game 2/ }).first().boundingBox())!;
  expect(Math.abs(first.y - second.y), "two games side by side").toBeLessThan(4);

  await page.goto("/#/files?path=%2Fdata");
  const name = shown(page).getByText(`${LONG_PKG}-part1.pkg`, { exact: true });
  await expect(name).toBeVisible();
  const box = (await name.boundingBox())!;
  expect(box.width, "the name's room").toBeGreaterThan(140);
  expect(box.height, "two lines").toBeGreaterThan(30);
  expect(await sidewaysOverflow(page)).toBeLessThanOrEqual(0);
  expect(errors).toEqual([]);
});

test("Files on a phone: the count beside the sort buttons stays on one line", async ({ page }) => {
  await start(page);
  await mockEngine(page, (path) =>
    path === "/api/ps4/fs/list"
      ? { body: { path: "/data", entries: [{ name: "pkg", kind: "dir", size: 0, mtime: 1765000000 }, { name: "note.txt", kind: "file", size: 5, mtime: 1765000000 }], more: false } }
      : undefined,
  );
  await page.addInitScript(() => window.localStorage.setItem("ps4upload.files.folders.v1", JSON.stringify(["/data/pkg", "/data/homebrew", "/mnt/usb0/games"])));
  await page.goto("/#/files");
  const count = shown(page).getByText("Items: 2");
  await expect(count).toBeVisible();
  const box = (await count.boundingBox())!;
  // One line of small text, not a letter per line.
  expect(box.height).toBeLessThan(30);
  expect(box.width).toBeGreaterThan(40);
  // The drives and saved folders are one row that scrolls sideways: its cut edge fades.
  const places = shown(page).getByTestId("files-drives");
  await expect.poll(() => places.evaluate((el) => (el.scrollWidth > el.clientWidth ? parseFloat(el.style.getPropertyValue("--fade-end")) : -1))).toBeGreaterThan(0);
});

test("Saves on a phone lists the games before the long Automatic backups card", async ({ page }) => {
  await start(page);
  await page.goto("/#/saves");
  const games = shown(page).getByText(/^Games with saves/);
  const auto = shown(page).getByRole("heading", { name: "Automatic backups" });
  await expect(games).toBeVisible();
  await expect(auto).toBeVisible();
  expect((await games.boundingBox())!.y).toBeLessThan((await auto.boundingBox())!.y);
});

test("Rooms with people in them fit a phone, and an Arabic host's tag stays in one piece", async ({ page }) => {
  const { errors } = watchErrors(page);
  await page.addInitScript(() => window.localStorage.setItem("ps4upload.rooms.notice", "1"));
  await seedConsole(page);
  await busyHub(page);
  await mockEngine(page, busyRoom);
  await page.goto("/#/play?mode=rooms");
  const cards = shown(page).getByTestId("room-card");
  await expect(cards).toHaveCount(PUBLIC_ROOMS.length);
  expect(await sidewaysOverflow(page)).toBeLessThanOrEqual(0);
  // Every card's buttons are inside the card and big enough for a finger.
  for (const b of await cards.locator("button").all()) {
    const box = (await b.boundingBox())!;
    expect(box.x + box.width, await b.textContent() ?? "").toBeLessThanOrEqual(360);
    expect(box.height).toBeGreaterThanOrEqual(36);
  }
  // The host's name and tag are each their own run of text: "77AB" is not split around the name.
  const arabic = cards.filter({ hasText: "FIFA 23" }).getByTestId("room-card-title");
  await expect(arabic.locator("bdi").last()).toHaveText(" 77AB");
  expect(errors).toEqual([]);
});

test("your room with players, viewers and someone asking fits a phone", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  await busyHub(page);
  await streamSocket(page);
  await mockEngine(page, (path, req) => streaming(path) ?? busyRoom(path, req));
  await page.goto("/#/play?mode=together");
  // Asking is a step of the room's card: the name, with Let in beside it.
  const ask = shown(page).getByTestId("pt-ask-row");
  await expect(ask).toContainText("Robin");
  await expect(ask.getByRole("button", { name: "Let in" })).toBeVisible();
  await expect(shown(page).getByText("Viewers (2 of 16)")).toBeVisible();
  // A session that runs with its picture not shown here is offered.
  await expect(shown(page).getByRole("button", { name: "Show it here" })).toBeVisible();
  expect(await sidewaysOverflow(page)).toBeLessThanOrEqual(0);
  expect(errors).toEqual([]);
});
