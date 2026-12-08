// Install from a link in a real browser, against a made-up engine (no PS4, no web download).
import { expect, test } from "@playwright/test";
import { mockEngine, openScreen, seedConsole, watchErrors } from "./fixtures/engine";

const LINK = "https://example.com/files/Game%20One.pkg";

test("a link goes through the checks onto the Install list", async ({ page }) => {
  const { errors } = watchErrors(page);
  await seedConsole(page);
  let streamed: unknown = null;
  await mockEngine(page, (path, req) => {
    if (path === "/api/ps4/install/preflight") {
      const body = JSON.parse(req.postData() ?? "{}") as { paths: string[] };
      return {
        body: {
          ok: true,
          need: 1000,
          free: 5e9,
          items: body.paths.map((p) => ({ path: p, file: "Game One.pkg", ok: true, checks: [] })),
        },
      };
    }
    if (path === "/api/ps4/install/stream") {
      streamed = JSON.parse(req.postData() ?? "{}");
      return { body: { ok: true, task: 7, content_id: "UP0102-CUSA33878_00-SLUS007480000000", type: "PS4GD", size: 1000 } };
    }
    if (path === "/api/ps4/install/status")
      return { body: { ok: true, task: 7, transferred: 1000, length: 1000, error: "0x00000000" } };
    return undefined;
  });
  await openScreen(page, "/install", "Install");

  const field = page.getByLabel("Link to a .pkg file (http or https)");
  await field.fill("example.com/game.pkg");
  await page.getByRole("button", { name: "Add to the list", exact: true }).last().click();
  await expect(page.getByText("That isn't a web link.", { exact: false })).toBeVisible();

  await field.fill(LINK);
  await page.getByRole("button", { name: "Add to the list", exact: true }).last().click();
  await expect(page.getByText("Game One.pkg", { exact: true }).first()).toBeVisible();
  await expect.poll(() => streamed).toMatchObject({ src: LINK });
  expect(errors).toEqual([]);
});
