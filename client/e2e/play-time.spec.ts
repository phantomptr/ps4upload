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
