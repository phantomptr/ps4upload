// Cheat repositories on the Cheats screen, against a made-up engine (no internet, no PS4).
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

test("cheat files for the games on the PS4 are listed and one is added", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let downloaded: unknown = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/cheats/repos")
      return { body: { repos: [{ id: "goldhen", name: "GoldHEN/GoldHEN_Cheat_Repository", url: "https://example.org" }] } };
    if (path === "/api/ps4/cheats/available")
      return {
        body: {
          failed: [],
          games: [
            {
              title_id: "CUSA07211",
              name: "Game One",
              version: "01.03",
              entries: [
                { filename: "CUSA07211_01.03.json", game_title: "Game One", format: "json", repo_id: "goldhen", title_id: "CUSA07211", game_version: "01.03", matches: true },
                { filename: "CUSA07211_01.00.json", game_title: "Game One", format: "json", repo_id: "goldhen", title_id: "CUSA07211", game_version: "01.00", matches: false },
              ],
            },
          ],
        },
      };
    if (path === "/api/ps4/cheats/download") {
      downloaded = JSON.parse(req.postData() ?? "{}");
      return { body: { id: "t9", dest: "/data/GoldHEN/cheats/json", title_id: "CUSA07211", version: "01.03", format: "json" } };
    }
    if (path === "/api/transfers")
      return { body: { transfers: [{ id: "t9", addr: "192.0.2.10", src: "x", dest: "y", state: "done", bytes_done: 1, bytes_total: 1 }] } };
    if (path === "/api/ps4/cheats") return { body: { goldhen: true, games: [] } };
    return undefined;
  });
  await openScreen(page, "/cheats", "Cheats");
  await page.getByRole("button", { name: "Look for my games" }).click();
  await expect(page.getByText("CUSA07211_01.03.json")).toBeVisible();
  await expect(page.getByText("For your version")).toHaveCount(1);
  await page.getByRole("button", { name: "Add CUSA07211_01.03.json to the PS4" }).click();
  await expect(page.getByRole("button", { name: "Add CUSA07211_01.03.json to the PS4" })).toHaveText("Added");
  expect(downloaded).toMatchObject({ repo_id: "goldhen", filename: "CUSA07211_01.03.json" });
  expect(errors).toEqual([]);
});
