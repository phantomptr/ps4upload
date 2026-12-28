// Activity & Logs › Stats › Play time in a real browser, against the made-up engine: the most played
// games, a year of them, the days, and the card saved as a picture. No PS4 is contacted.
import { expect, test } from "@playwright/test";
import { INTERNAL, mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const TITLE = "Activity & Logs";
const HOUR = 3600;

test("the play time card has the most played games and the days, and saves as a picture", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  // The made-up engine has no icons: the card shows letters.
  allow(/icon|Failed to load resource/);
  await seedConsole(page);
  const asked: string[] = [];
  const now = Math.floor(Date.now() / 1000 / HOUR) * HOUR;
  await mockEngine(page, (path, req) => {
    if (path !== "/api/ps4/play-history") return undefined;
    const q = new URL(req.url()).searchParams;
    asked.push(q.get("from") ?? "all");
    return {
      body: {
        titles: [
          { title_id: "CUSA00002", name: "Kart night", secs: q.get("from") ? 90_000 : 7_200 },
          { title_id: "CUSA00001", name: "A <b>long</b> adventure", secs: 36_000 },
          { title_id: "CUSA00003", name: null, secs: 20 },
        ],
        since: now - 40 * 24 * HOUR,
        hours: [{ at: now - 24 * HOUR, secs: { CUSA00001: 3000, CUSA00002: 600 } }],
      },
    };
  });
  await openScreen(page, "/tasks?tab=tasks&view=stats", TITLE);
  const card = page.getByTestId("play-time-card");
  await expect(card).toContainText("12h 0m");
  await expect(card).toContainText("My PS4 so far");
  await expect(card).toContainText(/Games played: 2 · since /);
  await expect(card.getByRole("listitem").first()).toContainText("A <b>long</b> adventure");
  await expect(page.getByTestId("play-time-days").getByRole("listitem")).toHaveText([/A <b>long<\/b> adventure 50m · Kart night 10m/]);
  await expect(page.getByText("PS4Upload can't read the PS4's own play time", { exact: false })).toBeVisible();

  const year = String(new Date().getFullYear());
  await page.getByTestId("play-time").getByRole("radio", { name: year }).click();
  await expect(card).toContainText(`My ${year} on PS4`);
  await expect(card.getByRole("listitem").first()).toContainText("Kart night");
  expect(asked).toContain("all");
  expect(asked).toContain(String(await page.evaluate((y) => new Date(y, 0, 1).getTime() / 1000, Number(year))));

  const download = page.waitForEvent("download");
  await page.getByTestId("play-time-save").click();
  const file = await download;
  expect(file.suggestedFilename()).toBe(`ps4-play-time-${year}.png`);
  await expect(page.getByText("Saved to your downloads.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("nothing counted yet is said, and a play time that can't be read can be tried again", async ({ page }) => {
  const { allow } = watchErrors(page);
  allow(/Failed to load resource/);
  await seedConsole(page);
  let broken = true;
  await mockEngine(page, (path) =>
    path === "/api/ps4/play-history" ? (broken ? INTERNAL : { body: { titles: [], since: null, hours: [] } }) : undefined,
  );
  await openScreen(page, "/tasks?tab=tasks&view=stats", TITLE);
  const play = page.getByTestId("play-time");
  const again = play.getByRole("button", { name: /again|retry/i });
  await expect(again).toBeVisible();
  broken = false;
  await again.click();
  await expect(play.getByText("Nothing was counted in this time yet.")).toBeVisible();
  await expect(page.getByTestId("play-time-save")).toBeDisabled();
});

test("a game's play time can be set by hand, and put back to what was counted", async ({ page }) => {
  const { errors, allow } = watchErrors(page);
  allow(/icon|Failed to load resource/);
  await seedConsole(page);
  const title = { title_id: "CUSA00002", name: "Kart night", secs: 3600, total_secs: 3600, chosen: false };
  const sets: unknown[] = [];
  const game = {
    title_id: "CUSA00002",
    name: "Kart night",
    state: "installed",
    installed: { version: "01.00", location: "internal", size: 30e9, add_ons: 0 },
    newest_version: null,
    copies: [],
    add_ons: [],
    missing_add_ons: 0,
    size: 0,
    reclaimable: 0,
    install_next: [],
    install_next_size: 0,
    ps4: true,
  };
  await mockEngine(page, (path, req) => {
    if (path === "/api/collection/games/CUSA00002") return { body: game };
    if (path === "/api/ps4/play-history") return { body: { titles: [title], kept: true, since: 1_798_000_000, hours: [] } };
    if (path !== "/api/ps4/play-history/total") return undefined;
    const b = req.postDataJSON() as { title_id: string; secs: number | null };
    sets.push([b.title_id, b.secs]);
    Object.assign(title, { total_secs: b.secs ?? title.secs, chosen: b.secs !== null });
    return { body: { title_id: b.title_id, total_secs: title.total_secs, chosen: title.chosen } };
  });
  await page.goto("/#/games/CUSA00002");
  const played = page.getByTestId("game-played");
  await expect(played).toContainText("Played 1h 0m");
  await page.getByTestId("game-played-edit").click();
  const edit = page.getByTestId("play-time-edit");
  await expect(edit.getByLabel("Hours")).toHaveValue("1");
  await edit.getByLabel("Minutes").fill("75");
  await expect(edit.getByRole("button", { name: "Save" })).toBeDisabled();
  await edit.getByLabel("Hours").fill("250");
  await edit.getByLabel("Minutes").fill("30");
  // Over the whole page, not inside the game's header, which cut it off.
  const box = await page.getByRole("dialog").locator("xpath=ancestor-or-self::*[contains(@class,'fixed')][1]").boundingBox();
  expect(box).toMatchObject({ x: 0, y: 0, ...page.viewportSize() });
  await page.screenshot({ path: "../output/playwright/play-time-edit.png" });
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit).toBeHidden();
  await expect(played).toContainText("Played 250h 30m");
  await page.getByTestId("game-played-edit").click();
  await edit.getByRole("button", { name: "Use what PS4Upload counted (1h 0m)" }).click();
  await expect(played).toContainText("Played 1h 0m");
  expect(sets).toEqual([
    ["CUSA00002", 901_800],
    ["CUSA00002", null],
  ]);
  expect(errors).toEqual([]);
});
