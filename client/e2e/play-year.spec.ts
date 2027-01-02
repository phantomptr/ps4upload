// "Play my year" in a real browser, against the made-up engine: the slides over the app by keys,
// buttons and swipe, and the saved HTML file opened from disk. No PS4 is contacted.
import { readFileSync } from "node:fs";
import { expect, test, type Browser, type Page } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const OUT = "../output/playwright/play-year";
const year = new Date().getFullYear();
/** An hour of this year, as the browser's clock has it (Unix seconds). */
const at = (month: number, day: number, hour: number) => new Date(year, month - 1, day, hour).getTime() / 1000;
const EVIL = `Kart <img src="https://evil.example/x.png" onerror="alert(1)"> & Friends`;
const GAMES = [
  { id: "CUSA00001", name: "The Long Way Home", hue: 20 },
  { id: "CUSA00002", name: EVIL, hue: 200 },
  { id: "CUSA00003", name: "Block Builder Ultimate Anniversary Edition", hue: 120 },
  { id: "CUSA00004", name: "Quiet Ocean", hue: 230 },
];

function history() {
  const hours: { at: number; secs: Record<string, number> }[] = [];
  const play = (id: string, month: number, day: number, from: number, n: number) => {
    for (let h = 0; h < n; h++) hours.push({ at: at(month, day, from + h), secs: { [id]: 3600 } });
  };
  for (let d = 1; d <= 9; d++) play("CUSA00001", 1, d, 20, 3);
  for (let d = 1; d <= 8; d++) play("CUSA00002", 1, d + 12, 19, 2);
  play("CUSA00003", 1, 25, 10, 6);
  play("CUSA00004", 1, 27, 21, 1);
  const secs = (id: string) => hours.reduce((n, h) => n + (h.secs[id] ?? 0), 0);
  return { hours, titles: GAMES.map((g) => ({ title_id: g.id, name: g.name, secs: secs(g.id) })) };
}

/** Made-up art, painted by the browser, so a slide looks like one with a game's own. */
async function paintings(browser: Browser): Promise<Map<string, Buffer>> {
  const page = await browser.newPage();
  const all = await page.evaluate((games) => {
    const canvas = document.createElement("canvas");
    const c = canvas.getContext("2d")!;
    const out: [string, string][] = [];
    for (const { id, hue } of games) {
      for (const [kind, w, h] of [["cover", 384, 384], ["back", 1600, 900]] as const) {
        [canvas.width, canvas.height] = [w, h];
        const sky = c.createLinearGradient(0, 0, 0, h);
        sky.addColorStop(0, `hsl(${hue + 30} 65% 55%)`);
        sky.addColorStop(1, `hsl(${hue} 70% 72%)`);
        const shape = (color: string, points: [number, number][]) => {
          c.fillStyle = color;
          c.beginPath();
          for (const [x, y] of points) c.lineTo(x * w, y * h);
          c.fill();
        };
        c.fillStyle = sky;
        c.fillRect(0, 0, w, h);
        c.fillStyle = `hsl(${hue + 40} 90% 78%)`;
        c.beginPath();
        c.arc(w * 0.72, h * 0.3, h * 0.11, 0, 7);
        c.fill();
        shape(`hsl(${hue + 15} 50% 34%)`, [[0, 0.3], [1, 0.75], [1, 1], [0, 1]]);
        shape(`hsl(${hue} 45% 22%)`, [[0, 0.85], [1, 0.45], [1, 1], [0, 1]]);
        out.push([`${kind}-${id}`, canvas.toDataURL("image/jpeg", 0.85).split(",")[1]]);
      }
    }
    return out;
  }, GAMES);
  await page.close();
  return new Map(all.map(([key, data]) => [key, Buffer.from(data, "base64")]));
}

async function open(page: Page, art: Map<string, Buffer>, lang?: string) {
  const asked: string[] = [];
  await seedConsole(page);
  if (lang) await page.addInitScript((l) => window.localStorage.setItem("ps4upload.lang", l), lang);
  await mockEngine(page, (path, req) => {
    if (path !== "/api/ps4/play-history") return undefined;
    const q = new URL(req.url()).searchParams;
    const h = history();
    return { body: { titles: h.titles, since: at(1, 1, 20), hours: q.get("every_hour") === "true" ? h.hours : [] } };
  });
  await page.route(
    (url) => url.pathname === "/api/ps4/games/icon",
    async (route) => {
      const q = new URL(route.request().url()).searchParams;
      const key = `${q.get("kind") ?? "cover"}-${q.get("title_id")}`;
      asked.push(key);
      const body = art.get(key);
      // The last game has no large picture.
      if (!body || key === "back-CUSA00004") return route.fulfill({ status: 404, json: { error: "no picture" } });
      return route.fulfill({ contentType: "image/jpeg", body });
    },
  );
  if (lang) await page.goto("/#/tasks?tab=tasks&view=stats");
  else await openScreen(page, "/tasks?tab=tasks&view=stats", "Activity & Logs");
  await expect(page.getByTestId("play-time-card")).toBeVisible();
  // All time is no year to play.
  await expect(page.getByTestId("play-year")).toHaveCount(0);
  await page.getByTestId("play-time").getByRole("radio").nth(1).click();
  return { asked };
}

const shown = (page: Page) => page.getByTestId("year-slide");

/** Nothing of the slide on show reaches past the window's sides. */
async function fits(page: Page) {
  const wide = await shown(page).evaluate((el) =>
    [...el.querySelectorAll(".yr-body *")]
      .filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width > 0 && (r.left < -0.5 || r.right > window.innerWidth + 0.5);
      })
      .map((e) => e.className || e.tagName),
  );
  expect(wide).toEqual([]);
}

/** The entry movement is over. */
async function settled(page: Page) {
  await shown(page).evaluate((el) => Promise.all(el.getAnimations({ subtree: true }).map((a) => a.finished)));
}

test("the slides play over the app by keys and buttons, and are saved as one file", async ({ page, browser }) => {
  const { errors, allow } = watchErrors(page);
  allow(/Failed to load resource/);
  const { asked } = await open(page, await paintings(browser));
  const slide = shown(page);
  await page.getByTestId("play-year").click();
  await expect(slide).toContainText(`My ${year} on PS4`);
  await expect(slide).toContainText("50h 0m");
  await expect(slide).toContainText("Games played: 4");
  await expect(page.getByTestId("year-place")).toHaveText("1 of 6");
  await expect(slide.locator(".yr-back img")).toBeVisible();
  await expect(slide.locator(".yr-top img")).toHaveCount(4);
  await settled(page);
  await page.screenshot({ path: `${OUT}-cover.png` });
  await fits(page);
  expect(await slide.evaluate((el) => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(0);

  await page.keyboard.press("ArrowRight");
  await expect(slide).toContainText("The Long Way Home");
  await expect(slide).toContainText(`Jan 1, ${year}`);
  await expect(slide).toContainText(`Jan 9, ${year}`);
  await settled(page);
  await page.screenshot({ path: `${OUT}-game.png` });
  await page.getByRole("button", { name: "Next slide" }).click();
  // A name is text, whatever is in it.
  await expect(slide).toContainText(EVIL);
  await expect(slide.locator("img[src^='http']")).toHaveCount(0);
  await page.keyboard.press("End");
  await expect(slide).toContainText("When you played");
  await expect(slide).toContainText("January");
  await expect(slide.locator(".yr-fact").nth(2)).toContainText("9");
  await settled(page);
  await page.screenshot({ path: `${OUT}-when.png` });

  const download = page.waitForEvent("download");
  await page.getByTestId("year-save").click();
  const file = await download;
  expect(file.suggestedFilename()).toBe(`ps4-my-year-${year}.html`);
  await file.saveAs(`${OUT}.html`);
  // It says so over the slides, not behind them.
  const said = page.getByTestId("toast").first();
  await expect(said).toBeVisible();
  const onTop = await said.evaluate((el) => {
    const r = el.getBoundingClientRect();
    return el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
  });
  expect(onTop).toBe(true);
  const backs = asked.filter((a) => a.startsWith("back"));
  expect(backs).toEqual([...new Set(backs)]);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("year-review")).toHaveCount(0);
  await expect(page.getByTestId("play-year")).toBeFocused();
  expect(errors).toEqual([]);

  const html = readFileSync(`${OUT}.html`, "utf8");
  expect(html.length).toBeLessThan(5_000_000);
  expect(html).not.toMatch(/<script/i);
  const other = await browser.newContext({ viewport: { width: 1280, height: 720 } });
  const saved = await other.newPage();
  const loaded: string[] = [];
  saved.on("request", (r) => loaded.push(r.url().slice(0, 60)));
  await saved.goto(new URL(`../${OUT}.html`, import.meta.url).href);
  await expect(saved.locator(".yr-slide")).toHaveCount(6);
  await expect(saved.locator("body")).toContainText(EVIL);
  // Every picture is in the file, and nothing else is asked for.
  expect(loaded.filter((u) => !/^(file|data):/.test(u))).toEqual([]);
  expect(await saved.locator("img").evaluateAll((all) => all.every((i) => (i as HTMLImageElement).naturalWidth > 0))).toBe(true);
  expect(await saved.locator("img").count()).toBe(12);
  await saved.setViewportSize({ width: 360, height: 740 });
  expect(await saved.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
  await other.close();
});

for (const lang of ["en", "de", "ar"]) {
  test.describe(`on a phone (${lang})`, () => {
    test.use({ viewport: { width: 360, height: 740 }, hasTouch: true });

    test("a swipe turns the slides, and each fits", async ({ page, browser }) => {
      await open(page, await paintings(browser), lang === "en" ? undefined : lang);
      await page.getByTestId("play-year").tap();
      const slide = shown(page);
      const swipe = (dx: number, dy = 0) =>
        page.getByTestId("year-review").evaluate(
          (el, [dx, dy]) => {
            const touch = (x: number, y: number) => new Touch({ identifier: 1, target: el, clientX: x, clientY: y });
            const send = (type: string, t: Touch, down: boolean) =>
              el.dispatchEvent(new TouchEvent(type, { bubbles: true, cancelable: true, touches: down ? [t] : [], changedTouches: [t] }));
            send("touchstart", touch(180, 300), true);
            send("touchend", touch(180 + dx, 300 + dy), false);
          },
          [dx, dy],
        );
      const place = async () => (await page.getByTestId("year-place").innerText()).replace(/\D*(\d).*/s, "$1");
      await expect(slide).toBeVisible();
      const first = await page.getByTestId("year-place").innerText();
      // Up and down scrolls, and a slip of the finger is no swipe.
      await swipe(-60, 200);
      await swipe(-20);
      expect(await page.getByTestId("year-place").innerText()).toBe(first);
      const on = lang === "ar" ? 120 : -120;
      for (let n = 1; n <= 6; n++) {
        await settled(page);
        await fits(page);
        // The end of a slide can be scrolled clear of the buttons over it.
        const clear = await slide.evaluate((el) => {
          el.scrollTop = el.scrollHeight;
          const last = el.querySelector(".yr-body")!.lastElementChild!.getBoundingClientRect().bottom;
          const foot = document.querySelector("[data-testid=year-foot] button")!.getBoundingClientRect().top;
          el.scrollTop = 0;
          return last <= foot;
        });
        expect(clear, `slide ${n}`).toBe(true);
        if (n === 1 || n === 6) await page.screenshot({ path: `${OUT}-phone-${lang}-${n}.png` });
        const was = await page.getByTestId("year-place").innerText();
        await swipe(on);
        if (n < 6) await expect(page.getByTestId("year-place")).not.toHaveText(was);
        else expect(await page.getByTestId("year-place").innerText()).toBe(was);
      }
      if (lang === "en") expect(await place()).toBe("6");
      await page.getByTestId("year-close").tap();
      await expect(page.getByTestId("year-review")).toHaveCount(0);
    });
  });
}
